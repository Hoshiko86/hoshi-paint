use super::super::{
    FloatRect, ResizeEdge,
    snap::{self, Anchor, Gesture},
};
use slint::winit_030::winit::dpi;

pub(super) struct Drag {
    pub(super) gesture: Gesture,
    pub(super) rect: FloatRect,
    pub(super) pointer: (f32, f32),
}

pub(super) fn snapped_drag(
    drag: &Drag,
    pointer: (f32, f32),
    workspace: FloatRect,
    others: &[FloatRect],
    minimum: (f32, f32),
) -> FloatRect {
    use ResizeEdge::*;
    let dx = pointer.0 - drag.pointer.0;
    let dy = pointer.1 - drag.pointer.1;
    let mut rect = drag.rect.clone();
    match drag.gesture {
        Gesture::Move => {
            rect.x += dx;
            rect.y += dy;
        }
        Gesture::Resize(edge) => {
            if matches!(edge, West | NorthWest | SouthWest) {
                rect.width = (rect.width - dx).max(minimum.0);
                rect.x += drag.rect.width - rect.width;
            } else if matches!(edge, East | NorthEast | SouthEast) {
                rect.width = (rect.width + dx).max(minimum.0);
            }
            if matches!(edge, North | NorthWest | NorthEast) {
                rect.height = (rect.height - dy).max(minimum.1);
                rect.y += drag.rect.height - rect.height;
            } else if matches!(edge, South | SouthWest | SouthEast) {
                rect.height = (rect.height + dy).max(minimum.1);
            }
        }
    }
    snap::snap(rect, workspace, others, drag.gesture, minimum)
}

/// Where a panel goes when the owner's workspace moves from `old` to `new`.
/// `None` for a free panel (no anchored edge): it keeps its screen position.
pub(super) fn followed(
    rect: &FloatRect,
    anchor: Anchor,
    old: &FloatRect,
    new: &FloatRect,
) -> Option<FloatRect> {
    (anchor != Anchor::default())
        .then(|| snap::follow(rect.clone(), anchor, old.clone(), new.clone()))
}

// Winit reports macOS screen positions using each window's backing scale.
// Convert them back to shared screen points, retaining Windows desktop pixels.
pub(super) fn screen_units_per_pixel(scale: f64, macos: bool) -> f32 {
    if macos { 1.0 / scale as f32 } else { 1.0 }
}

pub(super) fn to_screen(
    origin: dpi::PhysicalPosition<i32>,
    scale: f64,
    macos: bool,
    logical: FloatRect,
) -> FloatRect {
    let units = screen_units_per_pixel(scale, macos);
    let logical_scale = scale as f32 * units;
    FloatRect {
        x: origin.x as f32 * units + logical.x * logical_scale,
        y: origin.y as f32 * units + logical.y * logical_scale,
        width: logical.width * logical_scale,
        height: logical.height * logical_scale,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x: f32, y: f32, width: f32, height: f32) -> FloatRect {
        FloatRect {
            x,
            y,
            width,
            height,
        }
    }

    #[test]
    fn canvas_rect_uses_shared_screen_units() {
        let origin = dpi::PhysicalPosition::new(-200, 120);
        let canvas = rect(12., 40., 800., 600.);
        assert_eq!(
            to_screen(origin, 2., false, canvas.clone()),
            rect(-176., 200., 1600., 1200.)
        );
        assert_eq!(
            to_screen(origin, 2., true, canvas),
            rect(-88., 100., 800., 600.)
        );
    }

    #[test]
    fn moving_a_panel_snaps_from_the_original_pointer_position() {
        let workspace = rect(100., 50., 700., 500.);
        let drag = Drag {
            gesture: Gesture::Move,
            rect: rect(200., 90., 100., 120.),
            pointer: (210., 100.),
        };
        let snapped = snapped_drag(&drag, (705., 140.), workspace.clone(), &[], (80., 100.));
        assert_eq!(snapped, rect(700., 130., 100., 120.));
        let free = snapped_drag(&drag, (690., 140.), workspace, &[], (80., 100.));
        assert_eq!(free, rect(680., 130., 100., 120.));
    }

    #[test]
    fn free_panel_stays_put_when_the_owner_moves_or_resizes() {
        let old = rect(100., 50., 700., 500.);
        let panel = rect(150., 130., 100., 120.);
        for new in [rect(200., 100., 700., 500.), rect(100., 50., 900., 600.)] {
            assert_eq!(followed(&panel, Anchor::default(), &old, &new), None);
        }
    }

    #[test]
    fn end_start_panel_keeps_its_right_and_top_distances_when_the_owner_moves() {
        use snap::Edge::{End, Start};
        let old = rect(100., 50., 700., 500.);
        let new = rect(200., 100., 700., 500.);
        let panel = rect(690., 60., 100., 120.);
        let anchor = Anchor { x: End, y: Start };
        assert_eq!(
            followed(&panel, anchor, &old, &new),
            Some(rect(790., 110., 100., 120.))
        );
    }

    #[test]
    fn start_none_panel_follows_on_both_axes() {
        use snap::Edge;
        let old = rect(100., 50., 700., 500.);
        let new = rect(200., 100., 700., 500.);
        let panel = rect(100., 130., 100., 120.);
        let anchor = Anchor {
            x: Edge::Start,
            y: Edge::None,
        };
        assert_eq!(
            followed(&panel, anchor, &old, &new),
            Some(rect(200., 180., 100., 120.))
        );
    }

    #[test]
    fn snap_follow_keeps_an_unanchored_workspace_offset_when_the_owner_moves() {
        let old = rect(100., 50., 700., 500.);
        let new = rect(200., 100., 700., 500.);
        let panel = rect(150., 130., 100., 120.);
        assert_eq!(
            snap::follow(panel, snap::Anchor::default(), old, new),
            rect(250., 180., 100., 120.)
        );
    }

    #[test]
    fn resizing_preserves_the_opposite_edge_and_respects_minimum_size() {
        use ResizeEdge::*;
        let workspace = rect(0., 0., 800., 900.);
        let start = rect(100., 200., 300., 400.);
        for (edge, expected) in [
            (North, rect(100., 230., 300., 370.)),
            (South, rect(100., 200., 300., 430.)),
            (East, rect(100., 200., 320., 400.)),
            (West, rect(120., 200., 280., 400.)),
            (NorthEast, rect(100., 230., 320., 370.)),
            (NorthWest, rect(120., 230., 280., 370.)),
            (SouthEast, rect(100., 200., 320., 430.)),
            (SouthWest, rect(120., 200., 280., 430.)),
        ] {
            let drag = Drag {
                gesture: Gesture::Resize(edge),
                rect: start.clone(),
                pointer: (500., 600.),
            };
            assert_eq!(
                snapped_drag(&drag, (520., 630.), workspace.clone(), &[], (100., 100.)),
                expected,
                "{edge:?}"
            );
        }
        let drag = Drag {
            gesture: Gesture::Resize(NorthWest),
            rect: start,
            pointer: (500., 600.),
        };
        assert_eq!(
            snapped_drag(&drag, (900., 900.), workspace, &[], (280., 350.)),
            rect(120., 250., 280., 350.)
        );
    }
}
