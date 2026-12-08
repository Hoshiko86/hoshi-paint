//! Native ownership for floating panel windows (ADR 0008).
use slint::Window;
#[cfg(not(target_os = "macos"))]
use slint::winit_030::WinitWindowAccessor;

use super::{AppWindow, ColorPickerWindow, HistoryWindow, LayersWindow, ToolsWindow};

/// Whether the platform replaces the native floating panel frame.
pub(crate) fn frameless() -> bool {
    FLOATING == FloatingMode::OwnedWindow
}

// Owned panels bind their gestures together in bind_alpha, where all peers and
// the owner are available. In-window panels use the main window's own chrome.
macro_rules! bind_chrome {
    ($panel:expr) => {{
        $panel.set_window_chrome($crate::panel_windows::frameless());
    }};
}
pub(crate) use bind_chrome;

/// How the desktop hosts a floating panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FloatingMode {
    OwnedWindow,
    InWindow,
}

/// The platform's floating mode. The in-window host is introduced in slice 3.
pub(crate) const FLOATING: FloatingMode = if cfg!(any(target_os = "windows", target_os = "macos")) {
    FloatingMode::OwnedWindow
} else {
    FloatingMode::InWindow
};

/// Reads the platform's frame style for the panel ownership smoke.
fn has_frame(panel: &Window, main: &Window) -> Option<bool> {
    #[cfg(target_os = "macos")]
    {
        with_pair(panel, main, |pair| pair.has_frame())
    }
    #[cfg(target_os = "windows")]
    {
        let _ = main;
        panel.with_winit_window(|native| {
            // Winit retains WS_CAPTION for Windows shell behavior, but replaces
            // WM_NCCALCSIZE so the client fills the window (apart from a possible
            // one-pixel shadow inset). Compare the actual native dimensions.
            let outer = native.outer_size();
            let client = native.inner_size();
            native.is_decorated()
                || outer.width.abs_diff(client.width) > 1
                || outer.height.abs_diff(client.height) > 1
        })
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        let _ = main;
        panel.with_winit_window(|native| native.is_decorated())
    }
}

/// Links two live native windows after the panel is shown.
pub(crate) fn attach(panel: &Window, main: &Window) {
    if FLOATING == FloatingMode::OwnedWindow && !is_attached(panel, main) {
        #[cfg(any(target_os = "windows", target_os = "macos"))]
        let _ = with_pair(panel, main, |pair| pair.attach());
    }
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    fade::shown(panel, main);
    refresh_alpha(main);
}

/// Registers native gestures, workspace following and fading for owned panels.
pub(crate) fn bind_alpha(
    ui: &AppWindow,
    colors: &ColorPickerWindow,
    history: &HistoryWindow,
    layers: &LayersWindow,
    tools: &ToolsWindow,
) {
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    fade::bind(ui, colors, history, layers, tools);
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    let _ = (ui, colors, history, layers, tools);
}

/// Places an owned panel using workspace-relative logical coordinates.
pub(crate) fn place(
    main: &AppWindow,
    panel: super::layout::Panel,
    rect: super::FloatRect,
    anchor: super::snap::Anchor,
) {
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    fade::place(main, panel, rect, anchor);
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    let _ = (main, panel, rect, anchor);
}

/// Reads saved native geometry in logical coordinates relative to the workspace.
pub(crate) fn state(
    main: &AppWindow,
    panel: super::layout::Panel,
) -> Option<super::layout::PanelState> {
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    {
        fade::state(main, panel)
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        let _ = (main, panel);
        None
    }
}

/// Releases native ownership before the main window and hidden panels are suspended.
pub(crate) fn release_ownership(main: &AppWindow) {
    #[cfg(target_os = "windows")]
    fade::release_ownership(main);
    #[cfg(not(target_os = "windows"))]
    let _ = main;
}

/// Updates the owned panels after the main window's canvas layout changes.
pub(crate) fn refresh_alpha(main: &Window) {
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    fade::refresh(main);
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    let _ = main;
}

/// Sets the opacity of a native owned panel.
#[cfg(any(target_os = "windows", target_os = "macos"))]
fn set_panel_alpha(panel: &Window, alpha: f32) {
    let _ = with_panel(panel, |panel| panel.set_alpha(alpha.clamp(0.0, 1.0)));
}

/// Reads native alpha for the owned-panel smoke on Windows and macOS.
#[cfg(any(target_os = "windows", target_os = "macos"))]
fn panel_alpha(panel: &Window) -> Option<f32> {
    with_panel(panel, |panel| panel.alpha()).flatten()
}

impl AppWindow {
    /// Reads native ownership, frame and opacity for the desktop smoke checks.
    #[doc(hidden)]
    pub fn native_panel_status(&self, panel: &Window) -> (bool, Option<bool>, Option<f32>) {
        use slint::ComponentHandle;

        #[cfg(any(target_os = "windows", target_os = "macos"))]
        let alpha = panel_alpha(panel);
        #[cfg(not(any(target_os = "windows", target_os = "macos")))]
        let alpha = None;
        (
            is_attached(panel, self.window()),
            has_frame(panel, self.window()),
            alpha,
        )
    }
}

#[cfg(any(target_os = "windows", target_os = "macos"))]
fn with_panel<T>(window: &Window, visit: impl FnOnce(native::Panel) -> T) -> Option<T> {
    use raw_window_handle::HasWindowHandle;

    let window = window.window_handle();
    let handle = window.window_handle().ok()?;
    native::Panel::new(handle.as_raw()).map(visit)
}

#[cfg(any(test, target_os = "windows", target_os = "macos"))]
use super::{
    FloatRect, ResizeEdge,
    snap::{self, Gesture},
};
#[cfg(any(test, target_os = "windows", target_os = "macos"))]
use slint::winit_030::winit::dpi;

#[cfg(any(test, target_os = "windows", target_os = "macos"))]
struct Drag {
    gesture: Gesture,
    rect: FloatRect,
    pointer: (f32, f32),
}

#[cfg(any(test, target_os = "windows", target_os = "macos"))]
fn snapped_drag(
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

#[cfg(any(test, target_os = "windows", target_os = "macos"))]
// Winit reports macOS screen positions using each window's backing scale.
// Convert them back to shared screen points, retaining Windows desktop pixels.
fn screen_units_per_pixel(scale: f64, macos: bool) -> f32 {
    if macos { 1.0 / scale as f32 } else { 1.0 }
}

#[cfg(any(test, target_os = "windows", target_os = "macos"))]
fn to_screen(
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

#[cfg(any(target_os = "windows", target_os = "macos"))]
mod fade {
    use super::super::{DesktopTheme, FloatRect, snap::Anchor};
    use super::{
        AppWindow, ColorPickerWindow, Drag, Gesture, HistoryWindow, LayersWindow, ToolsWindow,
        Window, frameless, panel_alpha, screen_units_per_pixel, set_panel_alpha, snap,
        snapped_drag, to_screen,
    };
    use crate::layout::{self, Panel as LayoutPanel, PanelState};
    use slint::{
        ComponentHandle, Timer, TimerMode,
        winit_030::{
            EventResult, WinitWindowAccessor,
            winit::{
                dpi,
                event::{ElementState, MouseButton, WindowEvent},
                window::Window as NativeWindow,
            },
        },
    };
    use std::{
        cell::{Cell, RefCell},
        rc::{Rc, Weak},
        time::{Duration, Instant},
    };

    struct Registration {
        owner: slint::Weak<AppWindow>,
        refresh: Weak<dyn Fn()>,
        geometry: Weak<OwnedPanels>,
    }

    thread_local! {
        static OWNERS: RefCell<Vec<Registration>> = const { RefCell::new(Vec::new()) };
    }

    type VisitWindow = dyn Fn(&mut dyn FnMut(&Window));

    struct Panel {
        visit: Box<VisitWindow>,
        rect: RefCell<Option<FloatRect>>,
        anchor: Cell<Anchor>,
        drag: RefCell<Option<Drag>>,
        pending_gesture: Cell<Option<Gesture>>,
    }

    impl Panel {
        fn new<C: ComponentHandle>(panel: &C) -> Rc<Self>
        where
            slint::Weak<C>: 'static,
        {
            let weak = panel.as_weak();
            Rc::new(Self {
                visit: Box::new(move |visit| {
                    if let Some(panel) = weak.upgrade() {
                        visit(panel.window());
                    }
                }),
                rect: RefCell::new(None),
                anchor: Cell::default(),
                drag: RefCell::new(None),
                pending_gesture: Cell::default(),
            })
        }

        fn begin(&self, gesture: Gesture) {
            self.drag.borrow_mut().take();
            self.pending_gesture.set(Some(gesture));
        }

        fn end(&self, window: &Window, workspace: Option<FloatRect>) {
            self.pending_gesture.set(None);
            if self.drag.borrow_mut().take().is_some()
                && let Some(rect) = outer_rect(window)
            {
                if let Some(workspace) = workspace {
                    self.anchor.set(snap::anchor_of(rect.clone(), workspace));
                }
                self.rect.replace(Some(rect));
            }
        }
    }

    // The frame identifies native geometry independently of Slint layout.
    // AppKit may move child windows before dispatching the owner's move event.
    #[derive(PartialEq)]
    struct Frame {
        origin: dpi::PhysicalPosition<i32>,
        size: dpi::PhysicalSize<u32>,
        scale: f64,
    }

    struct Workspace {
        frame: Frame,
        rect: FloatRect,
    }

    struct OwnedPanels {
        main: slint::Weak<AppWindow>,
        workspace: RefCell<Option<Workspace>>,
        follow_pending: Cell<bool>,
        initialized: Cell<bool>,
        panels: [Rc<Panel>; 4],
    }

    impl OwnedPanels {
        fn workspace(&self) -> Option<Workspace> {
            let ui = self.main.upgrade()?;
            let (x, y) = workspace_origin(&ui);
            let workspace = FloatRect {
                x,
                y,
                width: ui.get_workspace_width(),
                height: ui.get_workspace_height(),
            };
            ui.window()
                .with_winit_window(|main| {
                    let frame = Frame {
                        origin: main.inner_position().ok()?,
                        size: main.inner_size(),
                        scale: main.scale_factor(),
                    };
                    Some(Workspace {
                        rect: to_screen(
                            frame.origin,
                            frame.scale,
                            cfg!(target_os = "macos"),
                            workspace,
                        ),
                        frame,
                    })
                })
                .flatten()
        }

        fn initialize(&self) -> bool {
            let Some(ui) = self.main.upgrade() else {
                return false;
            };
            if self.initialized.get()
                || ui.get_in_window_panels()
                || !ui.window().is_visible()
                || ui.get_modal_visible()
                || ui.get_workspace_width() <= 0.
                || ui.get_workspace_height() <= 0.
            {
                return false;
            }
            if !ui.window().has_winit_window() {
                return false;
            }
            let Some(workspace) = self.workspace() else {
                return false;
            };
            self.initialized.set(true);
            self.workspace.replace(Some(workspace));
            if ui.get_tools_visible() {
                let [_, _, _, tools] = &self.panels;
                (tools.visit)(&mut |window| {
                    if !window.is_visible() {
                        ui.invoke_show_tools();
                    }
                });
            }
            layout::initial(&ui);
            true
        }

        fn panel(&self, kind: LayoutPanel) -> &Panel {
            let [colors, history, layers, tools] = &self.panels;
            match kind {
                LayoutPanel::Tools => tools,
                LayoutPanel::History => history,
                LayoutPanel::Layers => layers,
                LayoutPanel::Colors => colors,
            }
        }

        fn place(&self, kind: LayoutPanel, rect: FloatRect, anchor: Anchor) {
            let panel = self.panel(kind);
            panel.anchor.set(anchor);
            panel.drag.borrow_mut().take();
            panel.pending_gesture.set(None);
            let mut actual = None;
            (panel.visit)(&mut |window| {
                if window.is_visible() {
                    apply_rect(window, &rect, true);
                    actual = outer_rect(window);
                }
            });
            panel.rect.replace(Some(actual.unwrap_or(rect)));
        }

        fn shown(&self, shown: &Window) {
            if self.workspace.borrow().is_none() {
                self.workspace.replace(self.workspace());
            }
            for panel in &self.panels {
                (panel.visit)(&mut |window| {
                    if std::ptr::eq(window, shown) {
                        let remembered = panel.rect.borrow().clone();
                        if let Some(rect) = remembered {
                            apply_rect(window, &rect, true);
                        } else {
                            panel.rect.replace(outer_rect(window));
                        }
                    }
                });
            }
        }

        fn observe(&self, panel: &Panel, window: &Window) {
            if !window.is_visible() {
                panel.drag.borrow_mut().take();
                panel.pending_gesture.set(None);
            } else if !self.follow_pending.get()
                && let Some(current) = self.workspace()
            {
                let same_frame = self
                    .workspace
                    .borrow()
                    .as_ref()
                    .is_none_or(|old| old.frame == current.frame);
                if same_frame {
                    self.workspace.replace(Some(current));
                    panel.rect.replace(outer_rect(window));
                }
            }
        }

        fn follow(&self) {
            let Some(current) = self.workspace() else {
                return;
            };
            let unchanged = self
                .workspace
                .borrow()
                .as_ref()
                .is_some_and(|old| old.frame == current.frame && old.rect == current.rect);
            let rect = current.rect.clone();
            let Some(previous) = self.workspace.replace(Some(current)) else {
                return;
            };
            if unchanged || rect.width <= 0.0 || rect.height <= 0.0 {
                return;
            }
            for panel in &self.panels {
                (panel.visit)(&mut |window| {
                    let start = panel.rect.borrow().clone();
                    if let Some(start) = start {
                        let next = snap::follow(
                            start,
                            panel.anchor.get(),
                            previous.rect.clone(),
                            rect.clone(),
                        );
                        let actual = if window.is_visible() {
                            apply_rect(window, &next, true);
                            outer_rect(window)
                        } else {
                            None
                        };
                        panel.rect.replace(Some(actual.unwrap_or(next)));
                    }
                });
            }
        }

        fn moved(&self, panel: &Panel, window: &Window, point: (f32, f32), min: (f32, f32)) {
            let Some(workspace) = self.workspace() else {
                return;
            };
            let Some((pointer, minimum)) = pointer_geometry(window, point, min) else {
                return;
            };
            if let Some(gesture) = panel.pending_gesture.take() {
                // The chrome forwards a pointer sample immediately after the begin callback.
                if let Some(rect) = outer_rect(window) {
                    panel.drag.replace(Some(Drag {
                        gesture,
                        rect,
                        pointer,
                    }));
                }
                return;
            }
            let Some((rect, resize)) = panel.drag.borrow().as_ref().map(|drag| {
                let others = self.peers(window);
                (
                    snapped_drag(drag, pointer, workspace.rect, &others, minimum),
                    matches!(drag.gesture, Gesture::Resize(_)),
                )
            }) else {
                return;
            };
            apply_rect(window, &rect, resize);
            panel.rect.replace(outer_rect(window));
        }

        fn peers(&self, moving: &Window) -> Vec<FloatRect> {
            let mut rects = Vec::with_capacity(self.panels.len() - 1);
            for panel in &self.panels {
                (panel.visit)(&mut |window| {
                    if !std::ptr::eq(window, moving)
                        && window.is_visible()
                        && let Some(rect) = outer_rect(window)
                    {
                        rects.push(rect);
                    }
                });
            }
            rects
        }
    }

    macro_rules! bind_gestures {
        ($panel:expr, $state:expr, $owner:expr) => {{
            let (weak, state) = ($panel.as_weak(), $state.clone());
            $panel.on_begin_move(move || {
                if frameless() {
                    state.begin(Gesture::Move);
                } else if let Some(panel) = weak.upgrade() {
                    let _ = panel
                        .window()
                        .with_winit_window(|native| native.drag_window());
                }
            });
            let state = $state.clone();
            $panel.on_begin_resize(move |edge| {
                if frameless() {
                    state.begin(Gesture::Resize(edge));
                }
            });
            for resize in [false, true] {
                let (weak, state, owner) =
                    ($panel.as_weak(), $state.clone(), Rc::downgrade(&$owner));
                let moved = move |x, y| {
                    if let (Some(panel), Some(owner)) = (weak.upgrade(), owner.upgrade()) {
                        owner.moved(
                            &state,
                            panel.window(),
                            (x, y),
                            (panel.get_chrome_min_width(), panel.get_chrome_min_height()),
                        );
                    }
                };
                if resize {
                    $panel.on_resize_moved(moved);
                } else {
                    $panel.on_move_moved(moved);
                }
            }
            let (weak, state, owner) = ($panel.as_weak(), $state.clone(), Rc::downgrade(&$owner));
            $panel.on_drag_ended(move || {
                if let (Some(panel), Some(owner)) = (weak.upgrade(), owner.upgrade()) {
                    state.end(
                        panel.window(),
                        owner.workspace().map(|workspace| workspace.rect),
                    );
                }
            });
        }};
    }

    fn workspace_origin(ui: &AppWindow) -> Point {
        (
            ui.get_canvas_left() - ui.get_canvas_layout_x(),
            ui.get_canvas_top() - ui.get_canvas_layout_y(),
        )
    }

    fn screen_rect(window: &Window, logical: FloatRect) -> Option<FloatRect> {
        window
            .with_winit_window(|native| {
                Some(to_screen(
                    native.inner_position().ok()?,
                    native.scale_factor(),
                    cfg!(target_os = "macos"),
                    logical,
                ))
            })
            .flatten()
    }

    fn outer_rect(window: &Window) -> Option<FloatRect> {
        window
            .with_winit_window(|native| {
                let position = native.outer_position().ok()?;
                let size = native.outer_size();
                let units =
                    screen_units_per_pixel(native.scale_factor(), cfg!(target_os = "macos"));
                Some(FloatRect {
                    x: position.x as f32 * units,
                    y: position.y as f32 * units,
                    width: size.width as f32 * units,
                    height: size.height as f32 * units,
                })
            })
            .flatten()
    }

    fn frame_size(native: &NativeWindow) -> (u32, u32) {
        let outer = native.outer_size();
        let inner = native.inner_size();
        (
            outer.width.saturating_sub(inner.width),
            outer.height.saturating_sub(inner.height),
        )
    }

    type Point = (f32, f32);

    fn pointer_geometry(window: &Window, point: Point, minimum: Point) -> Option<(Point, Point)> {
        window
            .with_winit_window(|native| {
                let origin = native.inner_position().ok()?;
                let scale = native.scale_factor();
                let units = screen_units_per_pixel(scale, cfg!(target_os = "macos"));
                let frame = frame_size(native);
                let rect = to_screen(
                    origin,
                    scale,
                    cfg!(target_os = "macos"),
                    FloatRect {
                        x: point.0,
                        y: point.1,
                        width: minimum.0,
                        height: minimum.1,
                    },
                );
                Some((
                    (rect.x, rect.y),
                    (
                        rect.width + frame.0 as f32 * units,
                        rect.height + frame.1 as f32 * units,
                    ),
                ))
            })
            .flatten()
    }

    fn apply_rect(window: &Window, rect: &FloatRect, resize: bool) {
        window.with_winit_window(|native| {
            let to_physical =
                screen_units_per_pixel(native.scale_factor(), cfg!(target_os = "macos")).recip();
            if resize {
                let frame = frame_size(native);
                let width = ((rect.width * to_physical).round() as u32).saturating_sub(frame.0);
                let height = ((rect.height * to_physical).round() as u32).saturating_sub(frame.1);
                let size = dpi::PhysicalSize::new(width.max(1), height.max(1));
                if native.inner_size() != size {
                    let _ = native.request_inner_size(size);
                }
            }
            let position = dpi::PhysicalPosition::new(
                (rect.x * to_physical).round() as i32,
                (rect.y * to_physical).round() as i32,
            );
            if native.outer_position().ok() != Some(position) {
                native.set_outer_position(position);
            }
        });
    }

    pub(super) fn bind(
        ui: &AppWindow,
        colors: &ColorPickerWindow,
        history: &HistoryWindow,
        layers: &LayersWindow,
        tools: &ToolsWindow,
    ) {
        let geometry = Rc::new(OwnedPanels {
            main: ui.as_weak(),
            workspace: RefCell::new(None),
            follow_pending: Cell::new(false),
            initialized: Cell::new(false),
            panels: [
                Panel::new(colors),
                Panel::new(history),
                Panel::new(layers),
                Panel::new(tools),
            ],
        });
        let [colors_state, history_state, layers_state, tools_state] = &geometry.panels;
        bind_gestures!(colors, colors_state, geometry);
        bind_gestures!(history, history_state, geometry);
        bind_gestures!(layers, layers_state, geometry);
        bind_gestures!(tools, tools_state, geometry);
        let colors = track(ui, colors, &geometry, colors_state);
        let history = track(ui, history, &geometry, history_state);
        let layers = track(ui, layers, &geometry, layers_state);
        let tools = track(ui, tools, &geometry, tools_state);
        let refresh: Rc<dyn Fn()> = Rc::new(move || {
            colors();
            history();
            layers();
            tools();
        });
        OWNERS.with_borrow_mut(|owners| {
            owners.retain(|owner| owner.refresh.strong_count() != 0);
            owners.push(Registration {
                owner: ui.as_weak(),
                refresh: Rc::downgrade(&refresh),
                geometry: Rc::downgrade(&geometry),
            });
        });
        let startup = geometry.clone();
        Timer::single_shot(Duration::ZERO, move || {
            startup.initialize();
        });
        let image_changed = refresh.clone();
        ui.on_image_rect_changed(move || image_changed());
        // Slint keeps one event filter per window. Defer geometry until Slint
        // has propagated the event and recalculated the canvas layout.
        ui.window().on_winit_window_event(move |_, event| {
            let geometry_changed = matches!(
                event,
                WindowEvent::Moved(_)
                    | WindowEvent::Resized(_)
                    | WindowEvent::ScaleFactorChanged { .. }
            );
            // AppKit may paint the initial layout without sending a resize.
            let first_layout =
                !geometry.initialized.get() && matches!(event, WindowEvent::RedrawRequested);
            if (geometry_changed || first_layout) && !geometry.follow_pending.replace(true) {
                let (geometry, refresh) = (geometry.clone(), refresh.clone());
                Timer::single_shot(Duration::ZERO, move || {
                    geometry.follow_pending.set(false);
                    if !geometry.initialize() {
                        geometry.follow();
                    }
                    refresh();
                });
            }
            EventResult::Propagate
        });
    }

    fn with_owner<T>(main: &Window, find: impl FnOnce(&Registration) -> T) -> Option<T> {
        OWNERS.with_borrow(|owners| {
            owners
                .iter()
                .find(|entry| {
                    entry
                        .owner
                        .upgrade()
                        .is_some_and(|owner| std::ptr::eq(main, owner.window()))
                })
                .map(find)
        })
    }

    pub(super) fn place(main: &AppWindow, panel: LayoutPanel, mut rect: FloatRect, anchor: Anchor) {
        let (x, y) = workspace_origin(main);
        rect.x += x;
        rect.y += y;
        if let Some(rect) = screen_rect(main.window(), rect)
            && let Some(geometry) =
                with_owner(main.window(), |entry| entry.geometry.upgrade()).flatten()
        {
            geometry.place(panel, rect, anchor);
        }
    }

    /// Converts remembered screen geometry to workspace-relative logical pixels.
    pub(super) fn state(main: &AppWindow, kind: LayoutPanel) -> Option<PanelState> {
        let geometry = with_owner(main.window(), |entry| entry.geometry.upgrade()).flatten()?;
        let workspace = geometry.workspace.borrow();
        let workspace = workspace.as_ref()?;
        let panel = geometry.panel(kind);
        let rect = panel.rect.borrow().clone()?;
        let scale = workspace.frame.scale as f32
            * screen_units_per_pixel(workspace.frame.scale, cfg!(target_os = "macos"));
        Some(PanelState {
            open: kind.is_open(main),
            rect: FloatRect {
                x: ((rect.x - workspace.rect.x) / scale).max(0.),
                y: ((rect.y - workspace.rect.y) / scale).max(0.),
                width: rect.width / scale,
                height: rect.height / scale,
            },
            anchor: panel.anchor.get(),
        })
    }

    /// Detaches the registered Windows panel handles before the owner is hidden.
    #[cfg(target_os = "windows")]
    pub(super) fn release_ownership(main: &AppWindow) {
        let Some(geometry) = with_owner(main.window(), |entry| entry.geometry.upgrade()).flatten()
        else {
            return;
        };
        for panel in &geometry.panels {
            (panel.visit)(&mut |window| {
                let _ = super::with_pair(window, main.window(), |pair| pair.release());
            });
        }
    }

    pub(super) fn refresh(main: &Window) {
        if let Some(geometry) = with_owner(main, |entry| entry.geometry.upgrade()).flatten()
            && !geometry.initialize()
            && geometry.initialized.get()
        {
            // Slint can finish its workspace layout after the native resize
            // event. Follow before observing the new workspace and panel rects.
            geometry.follow();
        }
        if let Some(refresh) = with_owner(main, |entry| entry.refresh.upgrade()).flatten() {
            refresh();
        }
    }

    pub(super) fn shown(window: &Window, main: &Window) {
        if let Some(geometry) = with_owner(main, |entry| entry.geometry.upgrade()).flatten() {
            geometry.shown(window);
        }
    }

    #[derive(Clone, Copy, Default)]
    struct Interaction {
        hovered: bool,
        pressed: bool,
    }

    const FADE_DURATION: Duration = Duration::from_millis(150);
    const FADE_INTERVAL: Duration = Duration::from_millis(25);

    #[derive(Default)]
    struct Animation {
        timer: Timer,
        target: Cell<f32>,
    }

    impl Animation {
        fn fade_to<C: ComponentHandle>(self: &Rc<Self>, panel: &C, target: f32)
        where
            slint::Weak<C>: 'static,
        {
            let previous_target = self.target.replace(target);
            if previous_target == target && self.timer.running() {
                return;
            }
            let current = panel_alpha(panel.window()).unwrap_or(1.0);
            if (current - target).abs() <= 0.5 / 255.0 {
                self.timer.stop();
                return;
            }
            let start = Instant::now();
            let animation = Rc::downgrade(self);
            let panel = panel.as_weak();
            self.timer
                .start(TimerMode::Repeated, FADE_INTERVAL, move || {
                    let (Some(animation), Some(panel)) = (animation.upgrade(), panel.upgrade())
                    else {
                        return;
                    };
                    if !panel.window().is_visible() {
                        animation.timer.stop();
                        return;
                    }
                    let fraction =
                        (start.elapsed().as_secs_f32() / FADE_DURATION.as_secs_f32()).min(1.0);
                    if fraction >= 1.0 {
                        animation.timer.stop();
                    }
                    set_panel_alpha(panel.window(), current + (target - current) * fraction);
                });
        }
    }

    fn track<C: ComponentHandle>(
        ui: &AppWindow,
        panel: &C,
        geometry: &Rc<OwnedPanels>,
        placement: &Rc<Panel>,
    ) -> impl Fn() + use<C>
    where
        slint::Weak<C>: 'static,
    {
        let interaction = Rc::new(Cell::new(Interaction::default()));
        let (main, weak_panel) = (ui.as_weak(), panel.as_weak());
        let state = interaction.clone();
        let geometry = Rc::downgrade(geometry);
        let placement = placement.clone();
        let animation = Rc::new(Animation::default());
        let refresh = Rc::new(move || {
            if let (Some(ui), Some(panel)) = (main.upgrade(), weak_panel.upgrade()) {
                if let Some(geometry) = geometry.upgrade() {
                    geometry.observe(&placement, panel.window());
                }
                if panel.window().is_visible() {
                    if let Some(alpha) = target_alpha(&ui, panel.window(), state.get()) {
                        animation.fade_to(&panel, alpha);
                    }
                } else {
                    state.set(Interaction::default());
                    animation.timer.stop();
                }
            }
        });
        let update = refresh.clone();
        // Slint keeps one event filter per window, so a later
        // on_winit_window_event call on the same window replaces this one.
        panel.window().on_winit_window_event(move |_, event| {
            let mut state = interaction.get();
            match event {
                WindowEvent::CursorEntered { .. } => state.hovered = true,
                WindowEvent::CursorLeft { .. } => state.hovered = false,
                WindowEvent::Focused(false) => state.pressed = false,
                WindowEvent::MouseInput {
                    button: MouseButton::Left,
                    state: button,
                    ..
                } => state.pressed = *button == ElementState::Pressed,
                WindowEvent::Focused(true)
                | WindowEvent::Moved(_)
                | WindowEvent::Resized(_)
                | WindowEvent::ScaleFactorChanged { .. } => {}
                _ => return EventResult::Propagate,
            }
            interaction.set(state);
            update();
            EventResult::Propagate
        });
        move || refresh()
    }

    fn target_alpha(ui: &AppWindow, panel: &Window, state: Interaction) -> Option<f32> {
        let image = ui.get_image_rect();
        let image = screen_rect(
            ui.window(),
            FloatRect {
                x: ui.get_canvas_left() - ui.get_canvas_layout_x() + image.x,
                y: ui.get_canvas_top() - ui.get_canvas_layout_y() + image.y,
                ..image
            },
        )?;
        let overlap = ui.invoke_floating_overlaps(outer_rect(panel)?, image);
        let faded = ui.invoke_floating_faded(overlap, state.hovered, state.pressed);
        Some(if faded {
            ui.global::<DesktopTheme>().get_floating_panel_opacity()
        } else {
            1.0
        })
    }
}

/// Reads native ownership and, on Windows, the taskbar-related styles.
pub(crate) fn is_attached(panel: &Window, main: &Window) -> bool {
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    {
        with_pair(panel, main, |pair| pair.is_attached()).unwrap_or_default()
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        let _ = (panel, main);
        false
    }
}

#[cfg(any(target_os = "windows", target_os = "macos"))]
fn with_pair<T>(
    panel: &Window,
    main: &Window,
    use_pair: impl FnOnce(native::Pair) -> T,
) -> Option<T> {
    use raw_window_handle::HasWindowHandle;

    let panel = panel.window_handle();
    let main = main.window_handle();
    let panel_handle = panel.window_handle().ok()?;
    let main_handle = main.window_handle().ok()?;
    native::Pair::new(panel_handle.as_raw(), main_handle.as_raw()).map(use_pair)
}

#[cfg(target_os = "windows")]
mod native {
    use raw_window_handle::RawWindowHandle;
    use std::ptr::null_mut;
    use windows_sys::Win32::{
        Foundation::HWND,
        UI::WindowsAndMessaging::{
            GW_OWNER, GWL_EXSTYLE, GWLP_HWNDPARENT, GetLayeredWindowAttributes, GetWindow,
            GetWindowLongPtrW, IsWindowVisible, LWA_ALPHA, SW_HIDE, SW_SHOWNA, SWP_FRAMECHANGED,
            SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SetLayeredWindowAttributes,
            SetWindowLongPtrW, SetWindowPos, ShowWindow, WS_EX_APPWINDOW, WS_EX_LAYERED,
            WS_EX_TOOLWINDOW,
        },
    };

    pub(super) struct Panel(HWND);

    impl Panel {
        pub(super) fn new(handle: RawWindowHandle) -> Option<Self> {
            let RawWindowHandle::Win32(handle) = handle else {
                return None;
            };
            Some(Self(handle.hwnd.get() as HWND))
        }

        pub(super) fn alpha(&self) -> Option<f32> {
            if self.extended_style() & WS_EX_LAYERED as isize == 0 {
                return Some(1.0);
            }
            let mut alpha = 0;
            let mut flags = 0;
            // SAFETY: The panel HWND is live on this thread, and the non-null
            // output pointers refer to writable alpha and flag values.
            let read =
                unsafe { GetLayeredWindowAttributes(self.0, null_mut(), &mut alpha, &mut flags) };
            (read != 0 && flags & LWA_ALPHA != 0).then_some(f32::from(alpha) / 255.0)
        }

        pub(super) fn set_alpha(&self, alpha: f32) {
            let style = self.extended_style();
            // SAFETY: The HWND belongs to a live Slint window on this thread.
            // Only the extended layered style and constant opacity are changed.
            unsafe {
                if style & WS_EX_LAYERED as isize == 0 {
                    SetWindowLongPtrW(self.0, GWL_EXSTYLE, style | WS_EX_LAYERED as isize);
                }
                SetLayeredWindowAttributes(self.0, 0, (alpha * 255.0).round() as u8, LWA_ALPHA);
            }
        }

        fn extended_style(&self) -> isize {
            // SAFETY: The HWND belongs to a live Slint window on this thread.
            unsafe { GetWindowLongPtrW(self.0, GWL_EXSTYLE) }
        }
    }

    pub(super) struct Pair {
        panel: HWND,
        main: HWND,
    }

    impl Pair {
        pub(super) fn new(panel: RawWindowHandle, main: RawWindowHandle) -> Option<Self> {
            let (RawWindowHandle::Win32(panel), RawWindowHandle::Win32(main)) = (panel, main)
            else {
                return None;
            };
            (panel.hwnd != main.hwnd).then_some(Self {
                panel: panel.hwnd.get() as HWND,
                main: main.hwnd.get() as HWND,
            })
        }

        fn owner_is_main(&self) -> bool {
            // SAFETY: The panel HWND is borrowed from a live Slint window on the UI thread.
            (unsafe { GetWindow(self.panel, GW_OWNER) }) == self.main
        }

        fn extended_style(&self) -> isize {
            // SAFETY: The panel HWND is borrowed from a live Slint window on the UI thread.
            unsafe { GetWindowLongPtrW(self.panel, GWL_EXSTYLE) }
        }

        pub(super) fn is_attached(&self) -> bool {
            self.owner_is_main() && {
                let style = self.extended_style();
                style == tool_style(style)
            }
        }

        fn set_owner(&self, owner: HWND) {
            // SAFETY: The panel is live on this UI thread. The owner is either
            // the live main window from this pair or null to clear ownership.
            unsafe { SetWindowLongPtrW(self.panel, GWLP_HWNDPARENT, owner as isize) };
        }

        /// Clears ownership when the panel is attached to this main window.
        pub(super) fn release(&self) {
            if self.owner_is_main() {
                // Slint suspends hidden windows in arbitrary order. Destroying
                // the owner first would invalidate the panel's HWND.
                self.set_owner(null_mut());
            }
        }

        pub(super) fn attach(&self) {
            if !self.owner_is_main() {
                self.set_owner(self.main);
                if !self.owner_is_main() {
                    return;
                }
            }
            let style = self.extended_style();
            let updated = tool_style(style);
            if style == updated {
                return;
            }

            // The Shell updates a visible window's taskbar entry across a hide/show pair.
            // SAFETY: The HWND is borrowed from a live Slint window on the UI thread.
            let visible = unsafe { IsWindowVisible(self.panel) } != 0;
            if visible {
                // SAFETY: The live panel HWND is on the UI thread, and SW_HIDE only changes visibility.
                unsafe { ShowWindow(self.panel, SW_HIDE) };
            }
            // SAFETY: The live panel HWND is on the UI thread. Only extended style flags change.
            unsafe { SetWindowLongPtrW(self.panel, GWL_EXSTYLE, updated) };
            // SAFETY: The live panel HWND is on the UI thread. The flags preserve position,
            // size, activation and z-order, so the unused insert-after HWND may be null.
            unsafe {
                SetWindowPos(
                    self.panel,
                    null_mut(),
                    0,
                    0,
                    0,
                    0,
                    SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                )
            };
            if visible {
                // SAFETY: The live panel HWND is on the UI thread and was visible before this change.
                unsafe { ShowWindow(self.panel, SW_SHOWNA) };
            }
        }
    }

    fn tool_style(style: isize) -> isize {
        (style | WS_EX_TOOLWINDOW as isize) & !(WS_EX_APPWINDOW as isize)
    }
}

#[cfg(target_os = "macos")]
mod native {
    use objc2::{MainThreadMarker, rc::Retained};
    use objc2_app_kit::{NSView, NSWindow, NSWindowOrderingMode, NSWindowStyleMask};
    use raw_window_handle::RawWindowHandle;

    pub(super) struct Panel(Retained<NSWindow>);

    impl Panel {
        pub(super) fn new(handle: RawWindowHandle) -> Option<Self> {
            let RawWindowHandle::AppKit(handle) = handle else {
                return None;
            };
            let _main_thread = MainThreadMarker::new()?;
            // SAFETY: The non-null NSView is borrowed from a live Slint handle
            // on the AppKit main thread. window() retains the containing NSWindow.
            let window = unsafe { handle.ns_view.cast::<NSView>().as_ref() }.window()?;
            Some(Self(window))
        }

        pub(super) fn alpha(&self) -> Option<f32> {
            Some(self.0.alphaValue() as f32)
        }

        pub(super) fn set_alpha(&self, alpha: f32) {
            self.0.setAlphaValue(f64::from(alpha));
        }
    }

    pub(super) struct Pair {
        panel: Retained<NSWindow>,
        main: Retained<NSWindow>,
    }

    impl Pair {
        pub(super) fn new(panel: RawWindowHandle, main: RawWindowHandle) -> Option<Self> {
            let Panel(panel) = Panel::new(panel)?;
            let Panel(main) = Panel::new(main)?;
            (Retained::as_ptr(&panel) != Retained::as_ptr(&main)).then_some(Self { panel, main })
        }

        pub(super) fn has_frame(&self) -> bool {
            self.panel.styleMask().contains(NSWindowStyleMask::Titled)
        }

        pub(super) fn is_attached(&self) -> bool {
            self.panel
                .parentWindow()
                .is_some_and(|parent| Retained::as_ptr(&parent) == Retained::as_ptr(&self.main))
        }

        pub(super) fn attach(&self) {
            // SAFETY: These are distinct retained NSWindows from live Slint handles on
            // the AppKit main thread. This pairs the panel with its main window above it.
            unsafe {
                self.main
                    .addChildWindow_ordered(&self.panel, NSWindowOrderingMode::Above)
            };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{AppWindow, HistoryWindow};
    use super::*;
    use slint::ComponentHandle;

    #[test]
    fn floating_mode_matches_platform() {
        assert_eq!(
            FLOATING == FloatingMode::OwnedWindow,
            cfg!(any(target_os = "windows", target_os = "macos"))
        );
    }

    #[test]
    fn attaching_windows_without_native_handles_is_a_no_op() {
        i_slint_backend_testing::init_no_event_loop();
        let main = AppWindow::new().unwrap();
        let panel = HistoryWindow::new().unwrap();
        attach(panel.window(), main.window());
        assert!(!is_attached(panel.window(), main.window()));
    }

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
    fn unanchored_panel_keeps_its_workspace_offset_when_the_owner_moves() {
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
