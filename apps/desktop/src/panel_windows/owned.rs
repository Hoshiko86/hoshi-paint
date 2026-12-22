use super::super::{
    FloatRect,
    snap::{self, Anchor, Gesture},
};
use super::{
    AppWindow, ColorPickerWindow, HistoryWindow, LayersWindow, ToolsWindow, Window,
    fade::track,
    frameless,
    geometry::{Drag, followed, screen_units_per_pixel, snapped_drag, to_screen},
};
use crate::layout::{Panel as LayoutPanel, PanelState};
use hoshi_controller::convert::{saturating_i32, saturating_u32, unit_f32};
use slint::{
    ComponentHandle, Timer,
    winit_030::{
        EventResult, WinitWindowAccessor,
        winit::{dpi, event::WindowEvent, window::Window as NativeWindow},
    },
};
use std::{
    cell::{Cell, RefCell},
    rc::{Rc, Weak},
    time::Duration,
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

pub(super) struct Panel {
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

pub(super) struct OwnedPanels {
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
        super::apply_startup_layout(&ui);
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

    pub(super) fn observe(&self, panel: &Panel, window: &Window) {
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

    fn flush_follow(&self, refresh: &dyn Fn()) {
        if self.follow_pending.replace(false) {
            if !self.initialize() {
                self.follow();
            }
            refresh();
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
                    let Some(next) = followed(
                        &start,
                        panel.anchor.get(),
                        previous.rect.clone(),
                        rect.clone(),
                    ) else {
                        // AppKit may have moved the child along with its parent.
                        if window.is_visible() && outer_rect(window).as_ref() != Some(&start) {
                            apply_rect(window, &start, true);
                        }
                        return;
                    };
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
            let (weak, state, owner) = ($panel.as_weak(), $state.clone(), Rc::downgrade(&$owner));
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

pub(super) fn screen_rect(window: &Window, logical: FloatRect) -> Option<FloatRect> {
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

pub(super) fn outer_rect(window: &Window) -> Option<FloatRect> {
    window
        .with_winit_window(|native| {
            let position = native.outer_position().ok()?;
            let size = native.outer_size();
            let units = screen_units_per_pixel(native.scale_factor(), cfg!(target_os = "macos"));
            Some(FloatRect {
                x: unit_f32(f64::from(position.x)) * units,
                y: unit_f32(f64::from(position.y)) * units,
                width: unit_f32(f64::from(size.width)) * units,
                height: unit_f32(f64::from(size.height)) * units,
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
                    rect.width + unit_f32(f64::from(frame.0)) * units,
                    rect.height + unit_f32(f64::from(frame.1)) * units,
                ),
            ))
        })
        .flatten()
}

fn apply_rect(window: &Window, rect: &FloatRect, resize: bool) {
    window.with_winit_window(|native| {
        let to_physical =
            screen_units_per_pixel(native.scale_factor(), cfg!(target_os = "macos")).recip();
        let physical = |value: f32| f64::from((value * to_physical).round());
        if resize {
            let frame = frame_size(native);
            let width = saturating_u32(physical(rect.width)).saturating_sub(frame.0);
            let height = saturating_u32(physical(rect.height)).saturating_sub(frame.1);
            let size = dpi::PhysicalSize::new(width.max(1), height.max(1));
            if native.inner_size() != size {
                let _ = native.request_inner_size(size);
            }
        }
        let position = dpi::PhysicalPosition::new(
            saturating_i32(physical(rect.x)),
            saturating_i32(physical(rect.y)),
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
    ui.window().on_winit_window_event(move |_, event| {
        crate::key_position::capture(event);
        // A move needs no layout pass. Windows can suspend timers during a drag.
        if geometry.initialized.get() && matches!(event, WindowEvent::Moved(_)) {
            geometry.follow();
            refresh();
        } else if matches!(event, WindowEvent::RedrawRequested)
            && (geometry.initialized.get() || geometry.follow_pending.get())
        {
            // A redraw can arrive after layout but before the timer during a live resize.
            geometry.flush_follow(refresh.as_ref());
        } else if matches!(
            event,
            WindowEvent::Moved(_)
                | WindowEvent::Resized(_)
                | WindowEvent::ScaleFactorChanged { .. }
                | WindowEvent::RedrawRequested
        ) && !geometry.follow_pending.replace(true)
        {
            // Include the first redraw because AppKit may skip the initial resize.
            let (geometry, refresh) = (geometry.clone(), refresh.clone());
            Timer::single_shot(Duration::ZERO, move || {
                geometry.flush_follow(refresh.as_ref());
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
    let scale = unit_f32(workspace.frame.scale)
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

/// Reports whether this owner has acquired its initial native workspace.
pub(super) fn initialized(main: &Window) -> bool {
    with_owner(main, |entry| entry.geometry.upgrade())
        .flatten()
        .is_some_and(|geometry| geometry.initialized.get())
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
