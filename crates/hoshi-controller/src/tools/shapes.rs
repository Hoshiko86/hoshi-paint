//! Shape preview gestures with narrow document, modifier and pivot capabilities.
use super::{ControllerError, PointerInput, ToolBehavior, ToolCx};
use crate::convert;
use hoshi_core::{
    Shape, ShapeKind,
    geometry::{Frame, Point, ResizeConstraints, ResizeHandle},
};

/// One shape drag, retaining its original geometry for deterministic rebasing.
#[derive(Clone, Copy)]
pub(crate) enum ShapeGesture {
    CreateShape {
        anchor: (f64, f64),
    },
    Move {
        anchor: Point,
        original: Shape,
        pivot: Option<Point>,
    },
    Resize {
        original: Shape,
        handle: ResizeHandle,
        pointer_anchor: Point,
    },
    Rotate {
        original: Shape,
        pivot: Point,
        anchor_angle: f64,
    },
    Pivot {
        original: Point,
        anchor: Point,
    },
}

/// Tool-local shape drag; release leaves the document preview editable.
pub(crate) struct ShapeTool {
    /// Original frame and anchor for the active drag.
    pub(crate) gesture: ShapeGesture,
}

impl ShapeTool {
    fn original_shape(&mut self) -> Option<&mut Shape> {
        match &mut self.gesture {
            ShapeGesture::Move { original, .. }
            | ShapeGesture::Resize { original, .. }
            | ShapeGesture::Rotate { original, .. } => Some(original),
            ShapeGesture::CreateShape { .. } | ShapeGesture::Pivot { .. } => None,
        }
    }

    /// Keep the next pointer move from restoring the kind captured at drag start.
    pub(crate) fn set_kind(&mut self, kind: ShapeKind) {
        if let Some(original) = self.original_shape() {
            original.kind = kind;
        }
    }

    /// Keep the next pointer move from restoring the radius captured at drag start.
    pub(crate) fn set_corner_radius(&mut self, radius: f64) {
        if let Some(original) = self.original_shape() {
            original.corner_radius = radius;
        }
    }

    fn shape_at(template: Shape, x: i32, y: i32, width: u32, height: u32) -> Shape {
        Shape {
            x,
            y,
            width,
            height,
            ..template
        }
    }
    fn shape_from_drag(cx: &ToolCx<'_>, anchor: (f64, f64), point: (f64, f64)) -> Shape {
        if cx.modifiers.alt {
            // Alt fixes the creation center. Bounds may extend beyond the canvas;
            // the rasterizer clips them, just as it does when moving a shape.
            let mut half_width = (point.0 - anchor.0).abs();
            let mut half_height = (point.1 - anchor.1).abs();
            if cx.modifiers.shift {
                half_width = half_width.max(half_height);
                half_height = half_width;
            }
            let width = (2. * half_width)
                .round()
                .clamp(1., f64::from(hoshi_core::MAX_DIMENSION));
            let height = (2. * half_height)
                .round()
                .clamp(1., f64::from(hoshi_core::MAX_DIMENSION));
            return Self::shape_at(
                cx.template,
                convert::saturating_i32((anchor.0 - width / 2.).round()),
                convert::saturating_i32((anchor.1 - height / 2.).round()),
                convert::saturating_u32(width),
                convert::saturating_u32(height),
            );
        }
        // Bounds stay inside this small document. The gesture handler only calls
        // this for a drag with nonzero extent; a click alone creates no shape.
        let left = anchor
            .0
            .min(point.0)
            .floor()
            .min(f64::from(cx.document.width() - 1));
        let top = anchor
            .1
            .min(point.1)
            .floor()
            .min(f64::from(cx.document.height() - 1));
        let right = anchor.0.max(point.0).ceil();
        let bottom = anchor.1.max(point.1).ceil();
        let (left, top, width, height) = if cx.modifiers.shift {
            // Snap the fixed corner outward once, then use equal integer extents.
            // Limit both axes together so clipping cannot turn a square into a rectangle.
            let ax = if point.0 < anchor.0 {
                anchor.0.ceil()
            } else {
                anchor.0.floor()
            };
            let ay = if point.1 < anchor.1 {
                anchor.1.ceil()
            } else {
                anchor.1.floor()
            };
            let available_x = if point.0 < anchor.0 {
                ax
            } else {
                f64::from(cx.document.width()) - ax
            };
            let available_y = if point.1 < anchor.1 {
                ay
            } else {
                f64::from(cx.document.height()) - ay
            };
            let size = (right - left)
                .max(bottom - top)
                .min(available_x)
                .min(available_y)
                .max(1.0);
            (
                if point.0 < anchor.0 { ax - size } else { ax },
                if point.1 < anchor.1 { ay - size } else { ay },
                size,
                size,
            )
        } else {
            (left, top, right - left, bottom - top)
        };
        Self::shape_at(
            cx.template,
            convert::saturating_i32(left),
            convert::saturating_i32(top),
            convert::saturating_u32(width).max(1),
            convert::saturating_u32(height).max(1),
        )
    }
}
impl ToolBehavior for ShapeTool {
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
        input: PointerInput,
    ) -> Result<(), ControllerError> {
        if !input.x.is_finite() || !input.y.is_finite() {
            return Err(ControllerError::InvalidInput);
        }
        let p = cx.viewport.to_document(input.x, input.y);
        if !p.0.is_finite() || !p.1.is_finite() {
            return Err(ControllerError::InvalidInput);
        }
        let point = Point::new(p.0, p.1);
        match self.gesture {
            ShapeGesture::CreateShape { anchor } => {
                let p = (
                    p.0.clamp(0., f64::from(cx.document.width())),
                    p.1.clamp(0., f64::from(cx.document.height())),
                );
                if (p.0 == anchor.0 && p.1 == anchor.1)
                    || (!cx.modifiers.shift && (p.0 == anchor.0 || p.1 == anchor.1))
                {
                    cx.document.cancel_shape();
                } else {
                    let shape = Self::shape_from_drag(cx, anchor, p);
                    if cx.document.active_shape().is_some() {
                        cx.document.adjust_shape(shape)?
                    } else {
                        cx.document.begin_shape(shape)?
                    }
                }
            }
            ShapeGesture::Move {
                anchor,
                mut original,
                pivot,
            } => {
                let dx = convert::saturating_i32((point.x - anchor.x).round());
                let dy = convert::saturating_i32((point.y - anchor.y).round());
                original.x = original.x.saturating_add(dx);
                original.y = original.y.saturating_add(dy);
                cx.document.adjust_shape(original)?;
                *cx.pivot = pivot.map(|p| p.translated(f64::from(dx), f64::from(dy)));
            }
            ShapeGesture::Resize {
                original,
                handle,
                pointer_anchor,
            } => {
                let frame = Frame::from_shape(original).resized(
                    handle,
                    pointer_anchor,
                    point,
                    ResizeConstraints {
                        preserve_aspect: cx.modifiers.shift,
                        from_center: cx.modifiers.alt,
                    },
                );
                cx.document.adjust_shape(frame.apply_to(original))?;
            }
            ShapeGesture::Rotate {
                original,
                pivot,
                anchor_angle,
            } => {
                if point.distance(pivot) > f64::EPSILON {
                    let delta =
                        ((point.y - pivot.y).atan2(point.x - pivot.x) - anchor_angle).to_degrees();
                    let mut angle = f64::from(original.rotation_degrees) + delta;
                    if cx.modifiers.shift {
                        angle = (angle / 15.).round() * 15.;
                    }
                    cx.document.adjust_shape(
                        Frame::from_shape(original)
                            .rotated_about(pivot, angle)
                            .apply_to(original),
                    )?;
                }
            }
            ShapeGesture::Pivot { original, anchor } => {
                *cx.pivot = Some(original.translated(point.x - anchor.x, point.y - anchor.y))
            }
        }
        Ok(())
    }
    fn pointer_up(&mut self, _cx: &mut ToolCx<'_>) {}
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Controller, InputModifiers, Viewport};
    use hoshi_core::{Document, Pressure, ShapeKind};

    fn template() -> Shape {
        Controller::new(32, 32).unwrap().create_shape(0, 0, 1, 1)
    }

    fn drag_preview(
        kind: ShapeKind,
        anchor: (f64, f64),
        (x, y): (f64, f64),
        shift: bool,
        alt: bool,
    ) -> Option<Shape> {
        let mut document = Document::new(32, 24).unwrap();
        let mut cx = ToolCx {
            document: &mut document,
            viewport: &mut Viewport::default(),
            pivot: &mut None,
            template: Shape { kind, ..template() },
            modifiers: InputModifiers {
                shift,
                alt,
                ..InputModifiers::default()
            },
        };
        let mut tool = ShapeTool {
            gesture: ShapeGesture::CreateShape { anchor },
        };
        tool.pointer_move(
            &mut cx,
            PointerInput {
                x,
                y,
                pressure: Pressure::FULL,
            },
        )
        .unwrap();
        document.active_shape()
    }

    fn check_drag(anchor: (f64, f64), point: (f64, f64), bounds: [(i32, i32, u32, u32); 4]) {
        // Hand-computed bounds below are ordered plain, Shift, Alt, Shift+Alt.
        let modes = [(false, false), (true, false), (false, true), (true, true)];
        for ((shift, alt), expected) in modes.into_iter().zip(bounds) {
            for kind in [ShapeKind::Rectangle, ShapeKind::Ellipse] {
                let shape = drag_preview(kind, anchor, point, shift, alt).unwrap();
                assert_eq!(shape.kind, kind);
                let Shape {
                    x,
                    y,
                    width,
                    height,
                    ..
                } = shape;
                assert_eq!(
                    (x, y, width, height),
                    expected,
                    "{point:?} shift={shift} alt={alt}"
                );
                // Shift preserves equal sides even when one axis clips.
                if shift {
                    assert_eq!(width, height);
                }
                let (x, y) = (f64::from(x), f64::from(y));
                let (w, h) = (f64::from(width), f64::from(height));
                if alt {
                    // These even and odd spans admit the exact anchor as centre.
                    assert_eq!((x + w / 2., y + h / 2.), anchor);
                } else {
                    // The outward-snapped corner stays fixed as the other moves.
                    let (ax, ay) = anchor;
                    assert_eq!(
                        if point.0 < ax { x + w } else { x },
                        if point.0 < ax { ax.ceil() } else { ax.floor() }
                    );
                    assert_eq!(
                        if point.1 < ay { y + h } else { y },
                        if point.1 < ay { ay.ceil() } else { ay.floor() }
                    );
                }
            }
        }
    }

    #[test]
    fn fractional_diagonal_drags_snap_outwards_in_each_direction() {
        // For Alt, double the distance before rounding to odd spans of 7 and 13.
        let fractional = (12.5, 10.5);
        for (point, bounds) in [
            (
                (19.125, 13.875),
                [
                    (12, 10, 8, 4),
                    (12, 10, 8, 8),
                    (6, 7, 13, 7),
                    (6, 4, 13, 13),
                ],
            ),
            (
                (9.125, 17.125),
                [(9, 10, 4, 8), (5, 10, 8, 8), (9, 4, 7, 13), (6, 4, 13, 13)],
            ),
            (
                (5.875, 7.125),
                [(5, 7, 8, 4), (5, 3, 8, 8), (6, 7, 13, 7), (6, 4, 13, 13)],
            ),
            (
                (15.875, 3.875),
                [(12, 3, 4, 8), (12, 3, 8, 8), (9, 4, 7, 13), (6, 4, 13, 13)],
            ),
        ] {
            check_drag(fractional, point, bounds);
        }
    }

    #[test]
    fn drags_past_each_edge_clamp_the_pointer_before_sizing() {
        // On a 32 x 24 canvas Alt can put the opposite edge outside the canvas.
        for (point, bounds) in [
            (
                (-5., 13.),
                [
                    (0, 10, 12, 3),
                    (0, 10, 12, 12),
                    (0, 7, 24, 6),
                    (0, -2, 24, 24),
                ],
            ),
            (
                (40., 7.),
                [
                    (12, 7, 20, 3),
                    (12, 0, 10, 10),
                    (-8, 7, 40, 6),
                    (-8, -10, 40, 40),
                ],
            ),
            (
                (16., -4.),
                [
                    (12, 0, 4, 10),
                    (12, 0, 10, 10),
                    (8, 0, 8, 20),
                    (2, 0, 20, 20),
                ],
            ),
            (
                (8., 30.),
                [
                    (8, 10, 4, 14),
                    (0, 10, 12, 12),
                    (8, -4, 8, 28),
                    (-2, -4, 28, 28),
                ],
            ),
        ] {
            check_drag((12., 10.), point, bounds);
        }
    }

    #[test]
    fn only_shift_gives_axis_aligned_drags_a_second_dimension() {
        let anchor = (12., 10.);
        let kind = ShapeKind::Rectangle;
        // The moving axis sets the side. The stationary axis grows right or down.
        for (point, expected) in [((5., 10.), (5, 10, 7, 7)), ((12., 4.), (12, 4, 6, 6))] {
            assert_eq!(drag_preview(kind, anchor, point, false, false), None);
            let shape = drag_preview(kind, anchor, point, true, false).unwrap();
            assert_eq!((shape.x, shape.y, shape.width, shape.height), expected);
        }
        assert_eq!(drag_preview(kind, anchor, anchor, true, false), None);
    }

    #[test]
    fn create_drag_respects_shift_and_alt_and_leaves_an_editable_preview() {
        for (shift, alt, expected) in [
            (false, false, (10, 10, 8, 4)),
            (true, false, (10, 10, 8, 8)),
            (false, true, (2, 6, 16, 8)),
            (true, true, (2, 2, 16, 16)),
        ] {
            let mut document = Document::new(32, 32).unwrap();
            let mut viewport = Viewport::default();
            let mut pivot = None;
            let mut cx = ToolCx {
                document: &mut document,
                viewport: &mut viewport,
                pivot: &mut pivot,
                template: template(),
                modifiers: InputModifiers {
                    shift,
                    alt,
                    ..InputModifiers::default()
                },
            };
            let mut tool = ShapeTool {
                gesture: ShapeGesture::CreateShape { anchor: (10., 10.) },
            };
            tool.pointer_down(
                &mut cx,
                PointerInput {
                    x: 10.,
                    y: 10.,
                    pressure: Pressure::FULL,
                },
            )
            .unwrap();
            tool.pointer_move(
                &mut cx,
                PointerInput {
                    x: 18.,
                    y: 14.,
                    pressure: Pressure::FULL,
                },
            )
            .unwrap();
            tool.pointer_up(&mut cx);
            let shape = cx.document.active_shape().unwrap();
            assert_eq!((shape.x, shape.y, shape.width, shape.height), expected);
            assert_eq!(cx.document.undo_len(), 0);
            assert_eq!(
                cx.document.composite(false),
                Document::new(32, 32).unwrap().composite(false)
            );
        }
    }

    #[test]
    fn move_translates_the_pivot_and_pivot_drag_writes_through() {
        let mut document = Document::new(32, 32).unwrap();
        let original = Shape {
            x: 4,
            y: 4,
            width: 10,
            height: 10,
            ..template()
        };
        document.begin_shape(original).unwrap();
        let mut viewport = Viewport::default();
        let mut pivot = Some(Point::new(7., 8.));
        let mut cx = ToolCx {
            document: &mut document,
            viewport: &mut viewport,
            pivot: &mut pivot,
            template: template(),
            modifiers: InputModifiers::default(),
        };
        let mut tool = ShapeTool {
            gesture: ShapeGesture::Move {
                anchor: Point::new(2., 2.),
                original,
                pivot: *cx.pivot,
            },
        };
        tool.pointer_move(
            &mut cx,
            PointerInput {
                x: 5.,
                y: 6.,
                pressure: Pressure::FULL,
            },
        )
        .unwrap();
        assert_eq!(*cx.pivot, Some(Point::new(10., 12.)));
        assert_eq!(cx.document.active_shape().unwrap().x, 7);
        tool.gesture = ShapeGesture::Pivot {
            original: Point::new(10., 12.),
            anchor: Point::new(5., 6.),
        };
        tool.pointer_move(
            &mut cx,
            PointerInput {
                x: 7.,
                y: 3.,
                pressure: Pressure::FULL,
            },
        )
        .unwrap();
        assert_eq!(*cx.pivot, Some(Point::new(12., 9.)));
    }

    #[test]
    fn rotation_snaps_to_fifteen_degrees_with_shift() {
        let mut document = Document::new(32, 32).unwrap();
        let original = Shape {
            x: 4,
            y: 4,
            width: 10,
            height: 10,
            ..template()
        };
        document.begin_shape(original).unwrap();
        let mut viewport = Viewport::default();
        let mut pivot = None;
        let mut cx = ToolCx {
            document: &mut document,
            viewport: &mut viewport,
            pivot: &mut pivot,
            template: template(),
            modifiers: InputModifiers {
                shift: true,
                ..InputModifiers::default()
            },
        };
        let mut tool = ShapeTool {
            gesture: ShapeGesture::Rotate {
                original,
                pivot: Point::new(9., 9.),
                anchor_angle: 0.,
            },
        };
        tool.pointer_move(
            &mut cx,
            PointerInput {
                x: 19.,
                y: 12.,
                pressure: Pressure::FULL,
            },
        )
        .unwrap();
        assert_eq!(cx.document.active_shape().unwrap().rotation_degrees, 15);
    }

    #[test]
    fn nonfinite_pointer_preserves_preview_and_pivot() {
        let mut document = Document::new(32, 32).unwrap();
        document.begin_shape(template()).unwrap();
        let before = document.composite(true);
        let mut viewport = Viewport::default();
        let mut pivot = Some(Point::new(3., 4.));
        let mut cx = ToolCx {
            document: &mut document,
            viewport: &mut viewport,
            pivot: &mut pivot,
            template: template(),
            modifiers: InputModifiers::default(),
        };
        let mut tool = ShapeTool {
            gesture: ShapeGesture::CreateShape { anchor: (1., 1.) },
        };
        for x in [f64::NAN, f64::INFINITY] {
            assert_eq!(
                tool.pointer_move(
                    &mut cx,
                    PointerInput {
                        x,
                        y: 5.,
                        pressure: Pressure::FULL
                    }
                ),
                Err(ControllerError::InvalidInput)
            );
            assert_eq!(cx.document.composite(true), before);
            assert_eq!(*cx.pivot, Some(Point::new(3., 4.)));
        }
    }

    #[test]
    fn cancel_pointer_discards_a_shape_create_preview() {
        let mut controller = Controller::new(32, 32).unwrap();
        let before = controller.document().composite(false);
        controller.pointer_down(2., 2.).unwrap();
        controller.pointer_move(20., 20.).unwrap();
        assert!(controller.document().active_shape().is_some());
        controller.cancel_pointer().unwrap();
        assert!(!controller.is_dragging());
        assert!(controller.document().active_shape().is_none());
        assert_eq!(controller.document().composite(true), before);
        assert_eq!(controller.document().undo_len(), 0);
    }
}
