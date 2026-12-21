//! Line creation and editing in document coordinates.
use super::{PointerInput, ToolBehavior, ToolCx, ToolState};
use crate::{
    ActiveDrag, Controller, ControllerError, HANDLE_RADIUS, HandleKind, PointerButton, convert,
};
use hoshi_core::{
    LineCurve, RenderOptions,
    geometry::{Affine, Point},
};

/// A control point in start-to-end order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NubIndex {
    /// First endpoint.
    Start,
    /// First interior point.
    First,
    /// Second interior point.
    Second,
    /// Last endpoint.
    End,
}

/// Rebase every move on the original document-space press.
pub(crate) enum LineCurveTool {
    Draw {
        anchor: Point,
        template: LineCurve,
    },
    Rotate {
        center: Point,
        original: [Point; 4],
        anchor_angle: f64,
    },
    Edit {
        anchor: Point,
        original: [Point; 4],
        nub: Option<NubIndex>,
    },
}

fn nub_center(points: [Point; 4]) -> Point {
    let [first, rest @ ..] = points;
    let (mut min, mut max) = (first, first);
    for p in rest {
        min.x = min.x.min(p.x);
        min.y = min.y.min(p.y);
        max.x = max.x.max(p.x);
        max.y = max.y.max(p.y);
    }
    Point::new(min.x.midpoint(max.x), min.y.midpoint(max.y))
}

impl LineCurveTool {
    fn rotate(original: [Point; 4], center: Point, anchor: Point) -> Self {
        Self::Rotate {
            center,
            original,
            anchor_angle: (anchor.y - center.y).atan2(anchor.x - center.x),
        }
    }
}

impl Controller {
    /// Transform the live line and preserve any ongoing rotation at the last pointer.
    pub(crate) fn keyboard_line(
        &mut self,
        mut line: LineCurve,
        dx: i32,
        dy: i32,
        secondary: bool,
        control: bool,
    ) -> Result<(), ControllerError> {
        let rotation = match &mut self.drag {
            Some(ActiveDrag::Tool {
                state: ToolState::LineCurve(tool @ LineCurveTool::Rotate { .. }),
                ..
            }) => Some(tool),
            _ => None,
        };
        let center = match rotation.as_deref() {
            Some(LineCurveTool::Rotate { center, .. }) => *center,
            _ => nub_center(line.points),
        };
        let transform = if secondary {
            let step = if self.modifiers.shift { 15. } else { 1. };
            Affine::rotate_about(center, (f64::from(dx) + f64::from(dy)) * step)
        } else {
            let step = if control { 10. } else { 1. };
            Affine::translate(f64::from(dx) * step, f64::from(dy) * step)
        };
        line.points = line.points.map(|p| transform.apply(p));
        self.document.adjust_line(line)?;
        if let (Some(tool), Some((x, y))) = (rotation, self.last_pointer) {
            let (x, y) = self.viewport.to_document(x, y);
            *tool = LineCurveTool::rotate(line.points, transform.apply(center), Point::new(x, y));
        }
        Ok(())
    }

    fn line_template(&self, anchor: Point) -> LineCurve {
        let style = self.settings.line;
        let (color, pattern_color) = if self.edit_state.secondary_colors {
            (self.colors.secondary, self.colors.primary)
        } else {
            (self.colors.primary, self.colors.secondary)
        };
        LineCurve::straight(
            anchor,
            anchor,
            style.kind,
            [style.start_cap, style.end_cap],
            self.stroke_width_pixels(),
            color,
            RenderOptions {
                pattern_color,
                ..self.drawing_render_options()
            },
        )
    }

    /// Apply toolbar changes without changing the gesture or selection clip.
    pub(crate) fn refresh_line_style(&mut self) -> Result<(), ControllerError> {
        let template = self.line_template(Point::new(0., 0.));
        if let Some(line) = self.document.active_line() {
            self.document.adjust_line(LineCurve {
                points: line.points,
                ..template
            })?;
        }
        if let Some(ActiveDrag::Tool {
            state:
                ToolState::LineCurve(LineCurveTool::Draw {
                    template: current, ..
                }),
            ..
        }) = &mut self.drag
        {
            *current = template;
        }
        Ok(())
    }

    /// Prefer handles over the padded document bounds, then commit on click-away.
    pub(crate) fn begin_line_drag(
        &mut self,
        anchor: Point,
        input: PointerInput,
        button: PointerButton,
        hit: Option<HandleKind>,
    ) -> Result<(), ControllerError> {
        let pad = HANDLE_RADIUS / self.viewport.zoom;
        if let Some(line) = self.document.active_line() {
            let nub = match hit {
                Some(HandleKind::Nub(i)) => Some(i),
                _ => None,
            };
            let inside = line.bounds().is_some_and(|(x, y, w, h)| {
                let dx = anchor.x - convert::signed_f64(x);
                let dy = anchor.y - convert::signed_f64(y);
                (-pad..=f64::from(w) + pad).contains(&dx)
                    && (-pad..=f64::from(h) + pad).contains(&dy)
            });
            if nub.is_some() || hit == Some(HandleKind::Move) || inside {
                let tool = if button == PointerButton::Secondary {
                    LineCurveTool::rotate(line.points, nub_center(line.points), anchor)
                } else {
                    LineCurveTool::Edit {
                        anchor,
                        original: line.points,
                        nub,
                    }
                };
                return self.begin_tool(ToolState::LineCurve(tool), input, false);
            }
        }
        self.finish_edit()?;
        if !(0.0..f64::from(self.document.width())).contains(&anchor.x)
            || !(0.0..f64::from(self.document.height())).contains(&anchor.y)
        {
            return Ok(());
        }
        self.edit_state.secondary_colors = button == PointerButton::Secondary;
        let tool = LineCurveTool::Draw {
            anchor,
            template: self.line_template(anchor),
        };
        self.begin_tool(ToolState::LineCurve(tool), input, false)
    }
}

fn drawn_line(
    anchor: Point,
    x: f64,
    y: f64,
    template: LineCurve,
    modifiers: crate::InputModifiers,
) -> Option<LineCurve> {
    let (mut dx, mut dy) = (x - anchor.x, y - anchor.y);
    if dx == 0. && dy == 0. {
        return None;
    }
    if modifiers.shift {
        let step = 15_f64.to_radians();
        let angle = (dy.atan2(dx) / step).round() * step;
        let length = dx.hypot(dy);
        (dx, dy) = (length * angle.cos(), length * angle.sin());
    }
    let start = if modifiers.alt {
        anchor.translated(-dx, -dy)
    } else {
        anchor
    };
    Some(LineCurve::straight(
        start,
        anchor.translated(dx, dy),
        template.kind,
        [template.start_cap, template.end_cap],
        template.width,
        template.color,
        template.rendering,
    ))
}

impl ToolBehavior for LineCurveTool {
    fn pointer_down(
        &mut self,
        _cx: &mut ToolCx<'_>,
        _p: PointerInput,
    ) -> Result<(), ControllerError> {
        Ok(())
    }

    fn pointer_move(
        &mut self,
        cx: &mut ToolCx<'_>,
        p: PointerInput,
    ) -> Result<(), ControllerError> {
        let (x, y) = cx.viewport.to_document(p.x, p.y);
        match *self {
            Self::Draw { anchor, template } => {
                let Some(line) = drawn_line(anchor, x, y, template, cx.modifiers) else {
                    cx.document.cancel_line();
                    return Ok(());
                };
                if cx.document.active_line().is_some() {
                    cx.document.adjust_line(line)?;
                } else {
                    cx.document.begin_line(line)?;
                }
            }
            Self::Rotate {
                center,
                original,
                anchor_angle,
            } => {
                let mut line = cx
                    .document
                    .active_line()
                    .ok_or(hoshi_core::Error::NoActiveShape)?;
                let mut degrees = ((y - center.y).atan2(x - center.x) - anchor_angle).to_degrees();
                if cx.modifiers.shift {
                    degrees = (degrees / 15.).round() * 15.;
                }
                let rotation = Affine::rotate_about(center, degrees);
                line.points = original.map(|p| rotation.apply(p));
                cx.document.adjust_line(line)?;
            }
            Self::Edit {
                anchor,
                mut original,
                nub,
            } => {
                let mut line = cx
                    .document
                    .active_line()
                    .ok_or(hoshi_core::Error::NoActiveShape)?;
                let translate = |p: Point| p.translated(x - anchor.x, y - anchor.y);
                if let Some(index) = nub {
                    let [start, first, second, end] = &mut original;
                    let point = match index {
                        NubIndex::Start => start,
                        NubIndex::First => first,
                        NubIndex::Second => second,
                        NubIndex::End => end,
                    };
                    *point = translate(*point);
                    line.points = original;
                } else {
                    line.points = original.map(translate);
                }
                cx.document.adjust_line(line)?;
            }
        }
        Ok(())
    }
    fn pointer_up(&mut self, _cx: &mut ToolCx<'_>) {}
}
