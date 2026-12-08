//! Logical workspace geometry for in-window floating panels.
use crate::{
    AppWindow, FloatRect, FloatingPanel, ResizeEdge,
    layout::{self, Panel, PanelState},
    snap::{self, Anchor, Gesture},
};
use slint::ComponentHandle;
use std::{cell::Cell, rc::Rc};

const PANELS: [FloatingPanel; 4] = [
    FloatingPanel::Tools,
    FloatingPanel::Colors,
    FloatingPanel::History,
    FloatingPanel::Layers,
];

type Point = (f32, f32);

#[derive(Default)]
struct Anchors {
    tools: Anchor,
    colors: Anchor,
    history: Anchor,
    layers: Anchor,
}

impl Anchors {
    fn for_panel(&mut self, panel: FloatingPanel) -> &mut Anchor {
        match panel {
            FloatingPanel::Tools => &mut self.tools,
            FloatingPanel::Colors => &mut self.colors,
            FloatingPanel::History => &mut self.history,
            FloatingPanel::Layers => &mut self.layers,
        }
    }
}

thread_local! {
    // The layout and drag callbacks are bound by separate hosts. Use weak keys
    // to share anchors per window without changing the docking interface.
    static ANCHORS: Cell<Vec<(slint::Weak<AppWindow>, Anchors)>> = const { Cell::new(Vec::new()) };
}

fn with_anchors<R>(ui: &AppWindow, read: impl FnOnce(&mut Anchors) -> R) -> R {
    ANCHORS.with(|storage| {
        let mut windows = storage.take();
        windows.retain(|(weak, _)| weak.upgrade().is_some());
        let result = if let Some((_, anchors)) = windows.iter_mut().find(|(weak, _)| {
            weak.upgrade()
                .is_some_and(|other| std::ptr::eq(other.window(), ui.window()))
        }) {
            read(anchors)
        } else {
            let mut anchors = Anchors::default();
            let result = read(&mut anchors);
            windows.push((ui.as_weak(), anchors));
            result
        };
        storage.set(windows);
        result
    })
}

/// Reports whether the rectangles intersect with positive area.
pub(crate) fn overlaps(panel: FloatRect, canvas: FloatRect) -> bool {
    panel.x.max(canvas.x) < (panel.x + panel.width).min(canvas.x + canvas.width)
        && panel.y.max(canvas.y) < (panel.y + panel.height).min(canvas.y + canvas.height)
}

/// Reports whether a floating panel should be translucent.
pub(crate) fn faded(overlaps: bool, hovered: bool, active: bool) -> bool {
    overlaps && !hovered && !active
}

fn clamped(mut rect: FloatRect, area: Point) -> FloatRect {
    rect.x = rect.x.clamp(0.0, (area.0 - rect.width).max(0.0));
    // If the panel is taller than the workspace, pin its header to the top.
    rect.y = rect.y.clamp(0.0, (area.1 - rect.height).max(0.0));
    rect
}

fn moved(mut start: FloatRect, from: Point, to: Point, area: Point) -> FloatRect {
    start.x += to.0 - from.0;
    start.y += to.1 - from.1;
    clamped(start, area)
}

fn resize_axis(
    origin: f32,
    size: f32,
    delta: f32,
    minimum: f32,
    limit: f32,
    leading: bool,
) -> (f32, f32) {
    if leading {
        let end = origin + size;
        let start = (origin + delta).clamp(0.0, (end - minimum).max(0.0));
        (start, (end - start).max(minimum))
    } else {
        (
            origin,
            (size + delta).clamp(minimum, (limit - origin).max(minimum)),
        )
    }
}

fn resized(
    mut start: FloatRect,
    edge: ResizeEdge,
    from: Point,
    to: Point,
    minimum: Point,
    area: Point,
) -> FloatRect {
    use ResizeEdge::*;
    match edge {
        West | NorthWest | SouthWest | East | NorthEast | SouthEast => {
            (start.x, start.width) = resize_axis(
                start.x,
                start.width,
                to.0 - from.0,
                minimum.0,
                area.0,
                matches!(edge, West | NorthWest | SouthWest),
            );
        }
        North | South => {}
    }
    match edge {
        North | NorthWest | NorthEast | South | SouthWest | SouthEast => {
            (start.y, start.height) = resize_axis(
                start.y,
                start.height,
                to.1 - from.1,
                minimum.1,
                area.1,
                matches!(edge, North | NorthWest | NorthEast),
            );
        }
        East | West => {}
    }
    clamped(start, area)
}

impl FloatingPanel {
    fn visible(self, ui: &AppWindow) -> bool {
        match self {
            Self::Tools => ui.get_tools_float_visible(),
            Self::Colors => ui.get_colors_float_visible(),
            Self::History => ui.get_history_float_visible(),
            Self::Layers => ui.get_layers_float_visible(),
        }
    }

    fn minimum(self, ui: &AppWindow) -> Point {
        let rect = match self {
            Self::Tools => ui.get_tools_float_preferred(),
            Self::Colors => ui.get_colors_float_minimum(),
            Self::History => ui.get_history_float_minimum(),
            Self::Layers => ui.get_layers_float_minimum(),
        };
        (rect.width, rect.height)
    }

    fn rect(self, ui: &AppWindow) -> FloatRect {
        match self {
            Self::Tools => ui.get_tools_float(),
            Self::Colors => ui.get_colors_float(),
            Self::History => ui.get_history_float(),
            Self::Layers => ui.get_layers_float(),
        }
    }

    fn set_rect(self, ui: &AppWindow, rect: FloatRect) {
        match self {
            Self::Tools => ui.set_tools_float(rect),
            Self::Colors => ui.set_colors_float(rect),
            Self::History => ui.set_history_float(rect),
            Self::Layers => ui.set_layers_float(rect),
        }
    }
}

fn area(ui: &AppWindow) -> Point {
    (ui.get_workspace_width(), ui.get_workspace_height())
}

fn workspace(area: Point) -> FloatRect {
    FloatRect {
        x: 0.,
        y: 0.,
        width: area.0,
        height: area.1,
    }
}

fn floating_panel(panel: Panel) -> FloatingPanel {
    match panel {
        Panel::Tools => FloatingPanel::Tools,
        Panel::History => FloatingPanel::History,
        Panel::Layers => FloatingPanel::Layers,
        Panel::Colors => FloatingPanel::Colors,
    }
}

/// Reads the stored floating geometry, even when the panel is closed or docked.
pub(crate) fn state(ui: &AppWindow, panel: Panel) -> PanelState {
    let host = floating_panel(panel);
    PanelState {
        open: panel.is_open(ui),
        rect: host.rect(ui),
        anchor: with_anchors(ui, |anchors| *anchors.for_panel(host)),
    }
}

/// Places a panel in workspace coordinates and remembers its resize anchor.
pub(crate) fn place(ui: &AppWindow, panel: Panel, rect: FloatRect, anchor: Anchor) {
    let panel = floating_panel(panel);
    with_anchors(ui, |anchors| *anchors.for_panel(panel) = anchor);
    panel.set_rect(ui, clamped(rect, area(ui)));
}

/// Initializes the layout and follows panel anchors on workspace resize.
pub(super) fn arrange(ui: &AppWindow, previous_area: &Cell<Option<Point>>) {
    if !ui.get_in_window_panels() {
        return;
    }
    let area = area(ui);
    if area.0 <= 0.0 || area.1 <= 0.0 {
        return;
    }
    let Some(previous) = previous_area.replace(Some(area)) else {
        layout::initial(ui);
        return;
    };
    if previous == area {
        return;
    }
    for panel in PANELS {
        let anchor = with_anchors(ui, |anchors| *anchors.for_panel(panel));
        let rect = snap::follow(panel.rect(ui), anchor, workspace(previous), workspace(area));
        panel.set_rect(ui, rect);
    }
}

struct Drag {
    panel: FloatingPanel,
    gesture: Gesture,
    start: FloatRect,
    // The chrome reports main-window coordinates, so this stays stable when
    // the panel moves beneath a grabbed pointer.
    from: Option<Point>,
}

fn begin(ui: &AppWindow, drag: &Cell<Option<Drag>>, panel: FloatingPanel, gesture: Gesture) {
    drag.set(panel.visible(ui).then(|| Drag {
        panel,
        gesture,
        start: panel.rect(ui),
        from: None,
    }));
}

fn update(ui: &AppWindow, drag: &Cell<Option<Drag>>, panel: FloatingPanel, to: Point) {
    let Some(mut current) = drag.take() else {
        return;
    };
    if current.panel != panel {
        drag.set(Some(current));
        return;
    }
    if !panel.visible(ui) {
        return;
    }
    let Some(from) = current.from else {
        current.from = Some(to);
        drag.set(Some(current));
        return;
    };
    let area = area(ui);
    let minimum = panel.minimum(ui);
    let rect = match current.gesture {
        Gesture::Move => moved(current.start.clone(), from, to, area),
        Gesture::Resize(edge) => resized(current.start.clone(), edge, from, to, minimum, area),
    };
    let others: Vec<_> = PANELS
        .into_iter()
        .filter(|&other| other != panel && other.visible(ui))
        .map(|other| other.rect(ui))
        .collect();
    let snapped = snap::snap(rect, workspace(area), &others, current.gesture, minimum);
    drag.set(Some(current));
    panel.set_rect(ui, clamped(snapped, area));
}

/// Wires the shared move and resize state for the floating hosts.
pub(super) fn bind(ui: &AppWindow) {
    ui.on_floating_overlaps(overlaps);
    ui.on_floating_faded(faded);
    let drag = Rc::new(Cell::new(None));
    let (weak, state) = (ui.as_weak(), drag.clone());
    ui.on_begin_float_move(move |panel| {
        if let Some(ui) = weak.upgrade() {
            begin(&ui, &state, panel, Gesture::Move);
        }
    });
    let (weak, state) = (ui.as_weak(), drag.clone());
    ui.on_begin_float_resize(move |panel, edge| {
        if let Some(ui) = weak.upgrade() {
            begin(&ui, &state, panel, Gesture::Resize(edge));
        }
    });
    let (weak, state) = (ui.as_weak(), drag.clone());
    ui.on_float_move_moved(move |panel, x, y| {
        if let Some(ui) = weak.upgrade() {
            update(&ui, &state, panel, (x, y));
        }
    });
    let (weak, state) = (ui.as_weak(), drag.clone());
    ui.on_end_float_drag(move |panel| {
        let current = state.take();
        if current.as_ref().is_some_and(|drag| drag.panel != panel) {
            state.set(current);
        } else if current.is_some()
            && let Some(ui) = weak.upgrade()
            && panel.visible(&ui)
        {
            let anchor = snap::anchor_of(panel.rect(&ui), workspace(area(&ui)));
            with_anchors(&ui, |anchors| *anchors.for_panel(panel) = anchor);
        }
    });
    let weak = ui.as_weak();
    ui.on_float_resize_moved(move |panel, x, y| {
        if let Some(ui) = weak.upgrade() {
            update(&ui, &drag, panel, (x, y));
        }
    });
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
    fn overlap_requires_positive_intersection() {
        let canvas = rect(10., 10., 100., 100.);
        assert!(overlaps(rect(0., 0., 20., 20.), canvas.clone()));
        assert!(overlaps(rect(20., 20., 30., 30.), canvas.clone()));
        assert!(!overlaps(rect(0., 10., 10., 10.), canvas.clone()));
        assert!(!overlaps(rect(0., 0., 5., 5.), canvas.clone()));
        assert!(!overlaps(rect(20., 20., 0., 10.), canvas));
    }

    #[test]
    fn only_idle_unhovered_panels_over_canvas_fade() {
        for (overlap, hover, active, expected) in [
            (false, false, false, false),
            (false, false, true, false),
            (false, true, false, false),
            (false, true, true, false),
            (true, false, false, true),
            (true, false, true, false),
            (true, true, false, false),
            (true, true, true, false),
        ] {
            assert_eq!(faded(overlap, hover, active), expected);
        }
    }

    #[test]
    fn move_follows_pointer_and_clamps_each_side() {
        let start = rect(30., 40., 100., 120.);
        let area = (300., 260.);
        assert_eq!(
            moved(start.clone(), (70., 90.), (110., 120.), area),
            rect(70., 70., 100., 120.)
        );
        assert_eq!(
            moved(start.clone(), (0., 0.), (-400., -400.), area),
            rect(0., 0., 100., 120.)
        );
        assert_eq!(
            moved(start, (0., 0.), (400., 400.), area),
            rect(200., 140., 100., 120.)
        );
        let oversized = rect(30., 40., 340., 270.);
        assert_eq!(
            moved(oversized, (0., 0.), (75., 60.), area),
            rect(0., 0., 340., 270.)
        );
    }

    #[test]
    fn every_resize_edge_moves_the_corresponding_sides() {
        use ResizeEdge::*;
        let start = rect(30., 40., 100., 120.);
        for (edge, expected) in [
            (North, rect(30., 60., 100., 100.)),
            (South, rect(30., 40., 100., 140.)),
            (West, rect(40., 40., 90., 120.)),
            (East, rect(30., 40., 110., 120.)),
            (NorthWest, rect(40., 60., 90., 100.)),
            (NorthEast, rect(30., 60., 110., 100.)),
            (SouthWest, rect(40., 40., 90., 140.)),
            (SouthEast, rect(30., 40., 110., 140.)),
        ] {
            assert_eq!(
                resized(
                    start.clone(),
                    edge,
                    (0., 0.),
                    (10., 20.),
                    (70., 80.),
                    (300., 260.)
                ),
                expected
            );
        }
    }

    #[test]
    fn resize_respects_minimum_and_workspace() {
        let start = rect(30., 40., 100., 120.);
        let area = (300., 260.);
        let minimum = (70., 80.);
        assert_eq!(
            resized(
                start.clone(),
                ResizeEdge::NorthWest,
                (0., 0.),
                (500., 500.),
                minimum,
                area
            ),
            rect(60., 80., 70., 80.)
        );
        assert_eq!(
            resized(
                start.clone(),
                ResizeEdge::SouthEast,
                (0., 0.),
                (-500., -500.),
                minimum,
                area
            ),
            rect(30., 40., 70., 80.)
        );
        assert_eq!(
            resized(
                start,
                ResizeEdge::SouthEast,
                (0., 0.),
                (500., 500.),
                minimum,
                area
            ),
            rect(30., 40., 270., 220.)
        );
    }

    #[test]
    fn clamping_changes_only_the_origin() {
        let area = (300., 260.);
        assert_eq!(
            clamped(rect(-14., 80., 30., 30.), area),
            rect(0., 80., 30., 30.)
        );
        assert_eq!(
            clamped(rect(200., 220., 150., 90.), area),
            rect(150., 170., 150., 90.)
        );
        assert_eq!(
            clamped(rect(12., 14., 30., 30.), area),
            rect(12., 14., 30., 30.)
        );
    }
}
