//! Gradient creation and endpoint editing in document coordinates.
use super::{PointerInput, ToolBehavior, ToolCx, ToolState};
use crate::{Controller, ControllerError, HandleKind, NubIndex, PointerButton};
use hoshi_core::{Gradient, geometry::Point};

/// Offset from the pointer to the grabbed endpoint avoids a jump on a near hit.
pub(crate) enum GradientTool {
    Start(Point),
    End(Point),
}

impl Controller {
    /// Resolve color roles independently of whether the two colors are equal.
    pub(crate) fn gradient_template(&self, start: Point, end: Point, secondary: bool) -> Gradient {
        let settings = self.settings.gradient;
        Gradient {
            start,
            end,
            kind: settings.kind,
            repeat: settings.repeat,
            mode: settings.mode,
            colors: if secondary {
                [self.colors.secondary, self.colors.primary]
            } else {
                [self.colors.primary, self.colors.secondary]
            },
        }
    }

    /// Grab or swap a live endpoint, or start a new gradient at the press.
    pub(crate) fn begin_gradient_drag(
        &mut self,
        point: Point,
        input: PointerInput,
        button: PointerButton,
    ) -> Result<(), ControllerError> {
        if let Some(gradient) = self.document.active_gradient()
            && let Some(HandleKind::Nub(nub)) = self.hit_handle(input.x, input.y).map(|h| h.kind)
        {
            if button == PointerButton::Secondary {
                let secondary = !self.edit_state.secondary_colors;
                let swapped = self.gradient_template(gradient.start, gradient.end, secondary);
                self.document.adjust_gradient(swapped)?;
                self.edit_state.secondary_colors = secondary;
                return Ok(());
            }
            let offset = |p: Point| Point::new(p.x - point.x, p.y - point.y);
            let tool = match nub {
                NubIndex::Start => GradientTool::Start(offset(gradient.start)),
                NubIndex::End => GradientTool::End(offset(gradient.end)),
                NubIndex::First | NubIndex::Second => return Ok(()),
            };
            return self.begin_tool(ToolState::Gradient(tool), input, false);
        }

        self.finish_edit()?;
        let secondary = button == PointerButton::Secondary;
        let gradient = self.gradient_template(point, point, secondary);
        self.document.begin_gradient(gradient)?;
        self.edit_state.secondary_colors = secondary;
        self.begin_tool(
            ToolState::Gradient(GradientTool::End(Point::new(0., 0.))),
            input,
            false,
        )
    }
}

impl ToolBehavior for GradientTool {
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
        let Some(mut gradient) = cx.document.active_gradient() else {
            return Ok(());
        };
        let (endpoint, anchor, offset) = match *self {
            Self::Start(offset) => (&mut gradient.start, gradient.end, offset),
            Self::End(offset) => (&mut gradient.end, gradient.start, offset),
        };
        let (x, y) = cx.viewport.to_document(p.x, p.y);
        *endpoint = Point::new(x + offset.x, y + offset.y);
        if cx.modifiers.shift {
            let (dx, dy) = (endpoint.x - anchor.x, endpoint.y - anchor.y);
            let step = 15_f64.to_radians();
            let angle = (dy.atan2(dx) / step).round() * step;
            let length = dx.hypot(dy);
            *endpoint = anchor.translated(length * angle.cos(), length * angle.sin());
        }
        cx.document.adjust_gradient(gradient)?;
        Ok(())
    }

    fn pointer_up(&mut self, cx: &mut ToolCx<'_>) {
        if cx
            .document
            .active_gradient()
            .is_some_and(|g| g.start == g.end)
        {
            cx.document.cancel_gradient();
        }
    }
}
