//! Logical workspace snapping and anchoring for floating panels.
#![cfg_attr(not(test), expect(dead_code, reason = "wired by ADR 0012 slice 2"))]

use crate::{FloatRect, ResizeEdge};

/// Which workspace edge a panel is attached to on one axis.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Edge {
    #[default]
    None,
    Start,
    End,
}

/// Attachment on both axes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Anchor {
    /// Attachment along the horizontal axis.
    pub(crate) x: Edge,
    /// Attachment along the vertical axis.
    pub(crate) y: Edge,
}

/// The panel gesture and, for resizing, which edges are moving.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Gesture {
    Move,
    Resize(ResizeEdge),
}

// Slint derives only PartialEq for ResizeEdge, which has no payloads.
impl Eq for Gesture {}

/// Maximum distance in logical pixels at which edges snap.
pub(crate) const SNAP_DISTANCE: f32 = 10.0;

const ANCHOR_DISTANCE: f32 = 0.5;

#[derive(Clone, Copy)]
struct Span {
    start: f32,
    size: f32,
}

impl Span {
    fn end(self) -> f32 {
        self.start + self.size
    }

    fn near(self, other: Self) -> bool {
        self.start - other.end() <= SNAP_DISTANCE && other.start - self.end() <= SNAP_DISTANCE
    }

    fn anchor(self, workspace: Self) -> Edge {
        if (self.start - workspace.start).abs() <= ANCHOR_DISTANCE {
            Edge::Start
        } else if (self.end() - workspace.end()).abs() <= ANCHOR_DISTANCE {
            Edge::End
        } else {
            Edge::None
        }
    }

    fn follow(self, anchor: Edge, old: Self, new: Self) -> Self {
        let start = match anchor {
            Edge::Start | Edge::None => new.start + (self.start - old.start),
            Edge::End => new.end() - (old.end() - self.end()) - self.size,
        };
        Self {
            start: start.clamp(new.start, new.start + (new.size - self.size).max(0.0)),
            size: self.size.min(new.size),
        }
    }
}

fn horizontal(rect: &FloatRect) -> Span {
    Span {
        start: rect.x,
        size: rect.width,
    }
}

fn vertical(rect: &FloatRect) -> Span {
    Span {
        start: rect.y,
        size: rect.height,
    }
}

fn rect_from_spans(x: Span, y: Span) -> FloatRect {
    FloatRect {
        x: x.start,
        y: y.start,
        width: x.size,
        height: y.size,
    }
}

#[derive(Clone, Copy)]
enum AxisGesture {
    Fixed,
    Move,
    ResizeStart,
    ResizeEnd,
}

impl Gesture {
    fn axes(self) -> (AxisGesture, AxisGesture) {
        use AxisGesture::{Fixed, Move, ResizeEnd, ResizeStart};
        use ResizeEdge::*;
        match self {
            Self::Move => (Move, Move),
            Self::Resize(North) => (Fixed, ResizeStart),
            Self::Resize(South) => (Fixed, ResizeEnd),
            Self::Resize(East) => (ResizeEnd, Fixed),
            Self::Resize(West) => (ResizeStart, Fixed),
            Self::Resize(NorthEast) => (ResizeEnd, ResizeStart),
            Self::Resize(NorthWest) => (ResizeStart, ResizeStart),
            Self::Resize(SouthEast) => (ResizeEnd, ResizeEnd),
            Self::Resize(SouthWest) => (ResizeStart, ResizeEnd),
        }
    }
}

fn snap_axis(
    moving: Span,
    workspace: Span,
    targets: impl Iterator<Item = Span>,
    gesture: AxisGesture,
    minimum: f32,
) -> Span {
    if matches!(gesture, AxisGesture::Fixed) {
        return moving;
    }

    let mut best: Option<(f32, Span)> = None;
    let mut consider = |edge, target: f32| {
        let delta = match edge {
            Edge::Start => target - moving.start,
            Edge::End => target - moving.end(),
            Edge::None => return,
        };
        let distance = delta.abs();
        if distance > SNAP_DISTANCE || best.is_some_and(|(previous, _)| distance >= previous) {
            return;
        }

        let snapped = match (gesture, edge) {
            (AxisGesture::Move, Edge::Start) => Span {
                start: target,
                size: moving.size,
            },
            (AxisGesture::Move, Edge::End) => Span {
                start: target - moving.size,
                size: moving.size,
            },
            (AxisGesture::ResizeStart, Edge::Start) => Span {
                start: target,
                size: moving.end() - target,
            },
            (AxisGesture::ResizeEnd, Edge::End) => Span {
                start: moving.start,
                size: target - moving.start,
            },
            _ => return,
        };
        if matches!(gesture, AxisGesture::Move) || snapped.size >= minimum {
            best = Some((distance, snapped));
        }
    };

    // Visiting workspace edges first and keeping the first tie preserves target priority.
    consider(Edge::Start, workspace.start);
    consider(Edge::End, workspace.end());
    for target in targets {
        consider(Edge::Start, target.end());
        consider(Edge::End, target.start);
        consider(Edge::Start, target.start);
        consider(Edge::End, target.end());
    }
    best.map_or(moving, |(_, snapped)| snapped)
}

/// Snaps a panel's moving edges to nearby workspace or open-panel edges.
pub(crate) fn snap(
    moving: FloatRect,
    workspace: FloatRect,
    others: &[FloatRect],
    gesture: Gesture,
    minimum: (f32, f32),
) -> FloatRect {
    let (x, y) = (horizontal(&moving), vertical(&moving));
    let (x_gesture, y_gesture) = gesture.axes();
    rect_from_spans(
        snap_axis(
            x,
            horizontal(&workspace),
            others
                .iter()
                .filter(|other| y.near(vertical(other)))
                .map(horizontal),
            x_gesture,
            minimum.0,
        ),
        snap_axis(
            y,
            vertical(&workspace),
            others
                .iter()
                .filter(|other| x.near(horizontal(other)))
                .map(vertical),
            y_gesture,
            minimum.1,
        ),
    )
}

/// Finds the workspace edges within half a logical pixel of the panel.
pub(crate) fn anchor_of(rect: FloatRect, workspace: FloatRect) -> Anchor {
    Anchor {
        x: horizontal(&rect).anchor(horizontal(&workspace)),
        y: vertical(&rect).anchor(vertical(&workspace)),
    }
}

/// Preserves the panel's offsets from its anchored edges and clamps it inside the new workspace.
pub(crate) fn follow(rect: FloatRect, anchor: Anchor, old: FloatRect, new: FloatRect) -> FloatRect {
    rect_from_spans(
        horizontal(&rect).follow(anchor.x, horizontal(&old), horizontal(&new)),
        vertical(&rect).follow(anchor.y, vertical(&old), vertical(&new)),
    )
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

    fn anchor(x: Edge, y: Edge) -> Anchor {
        Anchor { x, y }
    }

    #[test]
    fn move_snaps_to_workspace_edges_within_the_threshold() {
        for (x, expected_x) in [(6.0, 0.0), (9.9, 0.0), (10.0, 0.0), (10.1, 10.1)] {
            assert_eq!(
                snap(
                    rect(x, 40.0, 20.0, 30.0),
                    rect(0.0, 0.0, 120.0, 100.0),
                    &[],
                    Gesture::Move,
                    (0.0, 0.0)
                ),
                rect(expected_x, 40.0, 20.0, 30.0)
            );
        }
        assert_eq!(
            snap(
                rect(12.0, 85.0, 20.0, 30.0),
                rect(10.0, 20.0, 120.0, 100.0),
                &[],
                Gesture::Move,
                (0.0, 0.0)
            ),
            rect(10.0, 90.0, 20.0, 30.0)
        );
    }

    #[test]
    fn move_snaps_adjacent_and_aligned_panel_edges() {
        let workspace = || rect(0.0, 0.0, 300.0, 300.0);
        for (other_y, expected_x, expected_y) in [
            (95.0, 57.0, 80.0),  // vertical overlap
            (115.0, 57.0, 85.0), // five-pixel gap
            (120.0, 57.0, 90.0), // ten-pixel gap
            (121.0, 50.0, 80.0), // too far apart
        ] {
            assert_eq!(
                snap(
                    rect(50.0, 80.0, 20.0, 30.0),
                    workspace(),
                    &[rect(77.0, other_y, 40.0, 30.0)],
                    Gesture::Move,
                    (0.0, 0.0),
                ),
                rect(expected_x, expected_y, 20.0, 30.0)
            );
        }
        assert_eq!(
            snap(
                rect(50.0, 85.0, 20.0, 20.0),
                workspace(),
                &[rect(77.0, 80.0, 40.0, 50.0)],
                Gesture::Move,
                (0.0, 0.0),
            ),
            rect(57.0, 80.0, 20.0, 20.0)
        );
    }

    #[test]
    fn move_prefers_nearest_then_workspace_then_panel_order() {
        for (panel_starts, initial_x, expected_x) in [
            ([50.0, 56.0], 5.0, 0.0),
            ([50.0, 56.0], 53.0, 50.0),
            ([56.0, 50.0], 53.0, 56.0),
            ([50.0, 56.0], 54.0, 56.0),
        ] {
            let others = panel_starts.map(|x| rect(x, 40.0, 40.0, 40.0));
            assert_eq!(
                snap(
                    rect(initial_x, 53.0, 40.0, 10.0),
                    rect(0.0, 0.0, 120.0, 100.0),
                    &others,
                    Gesture::Move,
                    (0.0, 0.0),
                ),
                rect(expected_x, 53.0, 40.0, 10.0)
            );
        }
    }

    #[test]
    fn resize_only_moves_the_selected_edges() {
        use ResizeEdge::*;
        for (edge, expected) in [
            (North, rect(5.0, 0.0, 90.0, 95.0)),
            (South, rect(5.0, 5.0, 90.0, 95.0)),
            (East, rect(5.0, 5.0, 95.0, 90.0)),
            (West, rect(0.0, 5.0, 95.0, 90.0)),
            (NorthEast, rect(5.0, 0.0, 95.0, 95.0)),
            (NorthWest, rect(0.0, 0.0, 95.0, 95.0)),
            (SouthEast, rect(5.0, 5.0, 95.0, 95.0)),
            (SouthWest, rect(0.0, 5.0, 95.0, 95.0)),
        ] {
            assert_eq!(
                snap(
                    rect(5.0, 5.0, 90.0, 90.0),
                    rect(0.0, 0.0, 100.0, 100.0),
                    &[],
                    Gesture::Resize(edge),
                    (30.0, 30.0),
                ),
                expected
            );
        }
    }

    #[test]
    fn resize_skips_candidates_below_the_minimum() {
        for (others, expected_width) in [
            (vec![rect(63.0, 40.0, 35.0, 30.0)], 15.0),
            (
                vec![rect(63.0, 40.0, 35.0, 30.0), rect(68.0, 40.0, 35.0, 30.0)],
                18.0,
            ),
        ] {
            assert_eq!(
                snap(
                    rect(50.0, 40.0, 15.0, 30.0),
                    rect(0.0, 0.0, 100.0, 100.0),
                    &others,
                    Gesture::Resize(ResizeEdge::East),
                    (15.0, 30.0),
                ),
                rect(50.0, 40.0, expected_width, 30.0)
            );
        }
    }

    #[test]
    fn anchor_detects_workspace_edges_with_half_pixel_tolerance() {
        use Edge::*;
        for (x, y, expected) in [
            (10.0, 20.0, anchor(Start, Start)),
            (90.0, 20.0, anchor(End, Start)),
            (10.0, 70.0, anchor(Start, End)),
            (90.0, 70.0, anchor(End, End)),
            (10.5, 45.0, anchor(Start, None)),
            (10.6, 45.0, anchor(None, None)),
        ] {
            assert_eq!(
                anchor_of(rect(x, y, 20.0, 30.0), rect(10.0, 20.0, 100.0, 80.0)),
                expected
            );
        }
    }

    #[test]
    fn follow_preserves_offsets_for_growth_and_workspace_translation() {
        use Edge::*;
        for (attachment, x, y) in [
            (anchor(End, End), 530.0, 360.0),
            (anchor(Start, Start), 130.0, 260.0),
            (anchor(End, None), 530.0, 260.0),
        ] {
            assert_eq!(
                follow(
                    rect(100.0, 200.0, 250.0, 180.0),
                    attachment,
                    rect(0.0, 0.0, 1200.0, 800.0),
                    rect(30.0, 60.0, 1600.0, 900.0),
                ),
                rect(x, y, 250.0, 180.0)
            );
        }
    }

    #[test]
    fn follow_clamps_origins_and_shrinks_only_oversized_dimensions() {
        let old = || rect(0.0, 0.0, 1200.0, 800.0);
        let new = || rect(30.0, 60.0, 400.0, 300.0);
        assert_eq!(
            follow(
                rect(900.0, 550.0, 220.0, 160.0),
                Anchor::default(),
                old(),
                new()
            ),
            rect(210.0, 200.0, 220.0, 160.0)
        );
        assert_eq!(
            follow(
                rect(30.0, 80.0, 600.0, 160.0),
                Anchor::default(),
                old(),
                new()
            ),
            rect(30.0, 140.0, 400.0, 160.0)
        );
    }

    #[test]
    fn zero_size_workspace_and_oversized_panels_stay_finite() {
        let empty = || rect(10.0, 20.0, 0.0, 0.0);
        let panel = || rect(14.0, 25.0, 250.0, 180.0);
        assert_eq!(
            snap(panel(), empty(), &[], Gesture::Move, (0.0, 0.0)),
            rect(10.0, 20.0, 250.0, 180.0)
        );
        let workspace = || rect(10.0, 20.0, 100.0, 100.0);
        assert_eq!(
            snap(panel(), workspace(), &[], Gesture::Move, (0.0, 0.0)),
            rect(10.0, 20.0, 250.0, 180.0)
        );
        assert_eq!(
            follow(panel(), Anchor::default(), workspace(), empty()),
            empty()
        );
    }
}
