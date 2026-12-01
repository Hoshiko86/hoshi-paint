//! Native ownership for floating panel windows (ADR 0008).
use slint::{
    PhysicalPosition, PhysicalSize, Window,
    winit_030::{WinitWindowAccessor, winit::window::ResizeDirection},
};
use std::cell::Cell;

use super::{AppWindow, ColorPickerWindow, HistoryWindow, LayersWindow, ResizeEdge, ToolsWindow};

/// Whether the platform replaces the native floating panel frame.
pub(crate) fn frameless() -> bool {
    FLOATING == FloatingMode::OwnedWindow
}

/// Starts the operating system's window drag from a header press.
pub(crate) fn begin_move(window: &Window) {
    if frameless() {
        let _ = window.with_winit_window(|native| native.drag_window());
    }
}

fn direction(edge: ResizeEdge) -> ResizeDirection {
    match edge {
        ResizeEdge::North => ResizeDirection::North,
        ResizeEdge::South => ResizeDirection::South,
        ResizeEdge::East => ResizeDirection::East,
        ResizeEdge::West => ResizeDirection::West,
        ResizeEdge::NorthEast => ResizeDirection::NorthEast,
        ResizeEdge::NorthWest => ResizeDirection::NorthWest,
        ResizeEdge::SouthEast => ResizeDirection::SouthEast,
        ResizeEdge::SouthWest => ResizeDirection::SouthWest,
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Bounds {
    position: PhysicalPosition,
    size: PhysicalSize,
}

#[derive(Clone, Copy)]
struct ResizeDrag {
    edge: ResizeEdge,
    bounds: Bounds,
    pointer: Option<PhysicalPosition>,
}

/// State for a single floating panel's drag when native resizing is unavailable.
#[derive(Default)]
pub(crate) struct Chrome {
    resize_drag: Cell<Option<ResizeDrag>>,
}

impl Chrome {
    /// Starts native resizing or records the starting bounds for a manual drag.
    pub(crate) fn begin_resize(&self, window: &Window, edge: ResizeEdge) {
        let fallback = if frameless() {
            window
                .with_winit_window(|native| {
                    native
                        .drag_resize_window(direction(edge))
                        .is_err()
                        .then(|| ResizeDrag {
                            edge,
                            bounds: Bounds {
                                position: window.position(),
                                size: window.size(),
                            },
                            pointer: None,
                        })
                })
                .flatten()
        } else {
            None
        };
        self.resize_drag.set(fallback);
    }

    /// Updates manual resizing using a point relative to the panel contents.
    pub(crate) fn resize_moved(
        &self,
        window: &Window,
        x: f32,
        y: f32,
        min_width: f32,
        min_height: f32,
    ) {
        let Some(mut drag) = self.resize_drag.get() else {
            return;
        };
        let Some(origin) = window
            .with_winit_window(|native| native.inner_position().ok())
            .flatten()
        else {
            return;
        };
        let scale = window.scale_factor();
        // Offset each event by the current content origin, since the window may
        // have moved since the previous event (especially along north/west).
        let pointer = PhysicalPosition::new(
            origin.x.saturating_add((x * scale).round() as i32),
            origin.y.saturating_add((y * scale).round() as i32),
        );
        let Some(start) = drag.pointer else {
            drag.pointer = Some(pointer);
            self.resize_drag.set(Some(drag));
            return;
        };
        let minimum = PhysicalSize::new(
            (min_width * scale).ceil() as u32,
            (min_height * scale).ceil() as u32,
        );
        let bounds = resize_bounds(drag.bounds, drag.edge, start, pointer, minimum);
        if bounds.size != window.size() {
            window.set_size(bounds.size);
        }
        if bounds.position != window.position() {
            window.set_position(bounds.position);
        }
    }
}

fn resize_bounds(
    bounds: Bounds,
    edge: ResizeEdge,
    start: PhysicalPosition,
    pointer: PhysicalPosition,
    minimum: PhysicalSize,
) -> Bounds {
    use ResizeEdge::{East, North, NorthEast, NorthWest, South, SouthEast, SouthWest, West};
    let dx = i64::from(pointer.x) - i64::from(start.x);
    let dy = i64::from(pointer.y) - i64::from(start.y);
    let horizontal = match edge {
        West | NorthWest | SouthWest => -1,
        East | NorthEast | SouthEast => 1,
        North | South => 0,
    };
    let vertical = match edge {
        North | NorthWest | NorthEast => -1,
        South | SouthWest | SouthEast => 1,
        West | East => 0,
    };
    let (x, width) = resize_axis(
        bounds.position.x,
        bounds.size.width,
        minimum.width,
        dx,
        horizontal,
    );
    let (y, height) = resize_axis(
        bounds.position.y,
        bounds.size.height,
        minimum.height,
        dy,
        vertical,
    );
    Bounds {
        position: PhysicalPosition::new(x, y),
        size: PhysicalSize::new(width, height),
    }
}

fn resize_axis(origin: i32, size: u32, minimum: u32, delta: i64, direction: i64) -> (i32, u32) {
    if direction == 0 {
        return (origin, size);
    }
    let start_size = i64::from(size);
    let next_size = (start_size + direction * delta).clamp(i64::from(minimum), i64::from(u32::MAX));
    // Keep the opposite edge in place, including when the minimum is reached.
    let next_origin = if direction < 0 {
        (i64::from(origin) + start_size - next_size).clamp(i64::from(i32::MIN), i64::from(i32::MAX))
            as i32
    } else {
        origin
    };
    (next_origin, next_size as u32)
}

// The generated window types share callback names, but have no common trait for them.
macro_rules! bind_chrome {
    ($panel:expr) => {{
        use $crate::panel_windows::{Chrome, begin_move, frameless};
        let panel = &$panel;
        panel.set_window_chrome(frameless());
        let weak = panel.as_weak();
        panel.on_begin_move(move || {
            if let Some(panel) = weak.upgrade() {
                begin_move(panel.window());
            }
        });
        let chrome = std::rc::Rc::new(Chrome::default());
        let resize = chrome.clone();
        let weak = panel.as_weak();
        panel.on_begin_resize(move |edge| {
            if let Some(panel) = weak.upgrade() {
                resize.begin_resize(panel.window(), edge);
            }
        });
        let weak = panel.as_weak();
        panel.on_resize_moved(move |x, y| {
            if let Some(panel) = weak.upgrade() {
                chrome.resize_moved(
                    panel.window(),
                    x,
                    y,
                    panel.get_chrome_min_width(),
                    panel.get_chrome_min_height(),
                );
            }
        });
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
#[allow(dead_code)]
pub(crate) fn has_frame(panel: &Window, main: &Window) -> Option<bool> {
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
    refresh_alpha(main);
}

/// Registers native fading for the four panels owned by the main window.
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

/// Updates the owned panels after the main window's canvas layout changes.
pub(crate) fn refresh_alpha(main: &Window) {
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    fade::refresh(main);
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    let _ = main;
}

/// Sets the opacity of a native owned panel.
#[cfg(any(target_os = "windows", target_os = "macos"))]
pub(crate) fn set_panel_alpha(panel: &Window, alpha: f32) {
    let _ = with_panel(panel, |panel| panel.set_alpha(alpha.clamp(0.0, 1.0)));
}

/// Reads native alpha for the owned-panel smoke on Windows and macOS.
#[cfg(any(target_os = "windows", target_os = "macos"))]
pub(crate) fn panel_alpha(panel: &Window) -> Option<f32> {
    with_panel(panel, |panel| panel.alpha()).flatten()
}

#[cfg(any(target_os = "windows", target_os = "macos"))]
fn with_panel<T>(window: &Window, visit: impl FnOnce(native::Panel) -> T) -> Option<T> {
    use raw_window_handle::HasWindowHandle;

    let window = window.window_handle();
    let handle = window.window_handle().ok()?;
    native::Panel::new(handle.as_raw()).map(visit)
}

#[cfg(any(target_os = "windows", target_os = "macos"))]
mod fade {
    use super::super::{DesktopTheme, FloatRect};
    use super::{
        AppWindow, ColorPickerWindow, HistoryWindow, LayersWindow, ToolsWindow, Window,
        panel_alpha, set_panel_alpha,
    };
    use slint::{
        ComponentHandle, Timer, TimerMode,
        winit_030::{
            EventResult, WinitWindowAccessor,
            winit::event::{ElementState, MouseButton, WindowEvent},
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
    }

    thread_local! {
        static OWNERS: RefCell<Vec<Registration>> = const { RefCell::new(Vec::new()) };
    }

    pub(super) fn bind(
        ui: &AppWindow,
        colors: &ColorPickerWindow,
        history: &HistoryWindow,
        layers: &LayersWindow,
        tools: &ToolsWindow,
    ) {
        let colors = track(ui, colors);
        let history = track(ui, history);
        let layers = track(ui, layers);
        let tools = track(ui, tools);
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
            });
        });
        let image_changed = refresh.clone();
        ui.on_image_rect_changed(move || image_changed());
        // Slint keeps one event filter per window, so a later
        // on_winit_window_event call on the same window replaces this one.
        ui.window().on_winit_window_event(move |_, event| {
            if matches!(
                event,
                WindowEvent::Moved(_)
                    | WindowEvent::Resized(_)
                    | WindowEvent::ScaleFactorChanged { .. }
            ) {
                refresh();
            }
            EventResult::Propagate
        });
    }

    pub(super) fn refresh(main: &Window) {
        let refresh = OWNERS.with_borrow(|owners| {
            owners.iter().find_map(|entry| {
                let owner = entry.owner.upgrade()?;
                if std::ptr::eq(main, owner.window()) {
                    entry.refresh.upgrade()
                } else {
                    None
                }
            })
        });
        if let Some(refresh) = refresh {
            refresh();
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

    fn track<C: ComponentHandle>(ui: &AppWindow, panel: &C) -> impl Fn() + use<C>
    where
        slint::Weak<C>: 'static,
    {
        let interaction = Rc::new(Cell::new(Interaction::default()));
        let (main, weak_panel) = (ui.as_weak(), panel.as_weak());
        let state = interaction.clone();
        let animation = Rc::new(Animation::default());
        let refresh = Rc::new(move || {
            if let (Some(ui), Some(panel)) = (main.upgrade(), weak_panel.upgrade()) {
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

    // On macOS winit scales screen positions with the individual window's
    // backing scale. Convert both windows back to shared AppKit screen points.
    fn screen_units_per_pixel(scale: f64) -> f32 {
        if cfg!(target_os = "macos") {
            1.0 / scale as f32
        } else {
            1.0
        }
    }

    fn target_alpha(ui: &AppWindow, panel: &Window, state: Interaction) -> Option<f32> {
        let image = ui.window().with_winit_window(|main| {
            let origin = main.inner_position().ok()?;
            let screen_units = screen_units_per_pixel(main.scale_factor());
            let scale = main.scale_factor() as f32 * screen_units;
            let image = ui.get_image_rect();
            let workspace_x = ui.get_canvas_left() - ui.get_canvas_layout_x();
            let workspace_y = ui.get_canvas_top() - ui.get_canvas_layout_y();
            Some(FloatRect {
                x: origin.x as f32 * screen_units + (workspace_x + image.x) * scale,
                y: origin.y as f32 * screen_units + (workspace_y + image.y) * scale,
                width: image.width * scale,
                height: image.height * scale,
            })
        });
        let bounds = panel.with_winit_window(|native| {
            let position = native.outer_position().ok()?;
            let size = native.outer_size();
            let screen_units = screen_units_per_pixel(native.scale_factor());
            Some(FloatRect {
                x: position.x as f32 * screen_units,
                y: position.y as f32 * screen_units,
                width: size.width as f32 * screen_units,
                height: size.height as f32 * screen_units,
            })
        });
        let overlap = ui.invoke_floating_overlaps(bounds.flatten()?, image.flatten()?);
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

        pub(super) fn attach(&self) {
            if !self.owner_is_main() {
                // SAFETY: Both HWNDs come from distinct live Slint windows on this UI thread.
                unsafe { SetWindowLongPtrW(self.panel, GWLP_HWNDPARENT, self.main as isize) };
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

    #[test]
    fn every_edge_maps_to_the_matching_native_direction() {
        use ResizeDirection as Native;
        for (edge, expected) in [
            (ResizeEdge::North, Native::North),
            (ResizeEdge::South, Native::South),
            (ResizeEdge::East, Native::East),
            (ResizeEdge::West, Native::West),
            (ResizeEdge::NorthEast, Native::NorthEast),
            (ResizeEdge::NorthWest, Native::NorthWest),
            (ResizeEdge::SouthEast, Native::SouthEast),
            (ResizeEdge::SouthWest, Native::SouthWest),
        ] {
            assert_eq!(direction(edge), expected);
        }
    }

    #[test]
    fn chrome_callbacks_without_a_native_window_do_nothing() {
        i_slint_backend_testing::init_no_event_loop();
        let panel = HistoryWindow::new().unwrap();
        let window = panel.window();
        let position = window.position();
        let size = window.size();
        let chrome = Chrome::default();
        begin_move(window);
        chrome.begin_resize(window, ResizeEdge::South);
        chrome.resize_moved(window, 50., 50., 20., 20.);
        assert_eq!(window.position(), position);
        assert_eq!(window.size(), size);
    }

    #[test]
    fn fallback_moves_only_the_grabbed_edges() {
        let initial = Bounds {
            position: PhysicalPosition::new(100, 200),
            size: PhysicalSize::new(300, 400),
        };
        let start = PhysicalPosition::new(500, 600);
        let pointer = PhysicalPosition::new(520, 630);
        for (edge, (x, y, width, height)) in [
            (ResizeEdge::North, (100, 230, 300, 370)),
            (ResizeEdge::South, (100, 200, 300, 430)),
            (ResizeEdge::East, (100, 200, 320, 400)),
            (ResizeEdge::West, (120, 200, 280, 400)),
            (ResizeEdge::NorthEast, (100, 230, 320, 370)),
            (ResizeEdge::NorthWest, (120, 230, 280, 370)),
            (ResizeEdge::SouthEast, (100, 200, 320, 430)),
            (ResizeEdge::SouthWest, (120, 200, 280, 430)),
        ] {
            assert_eq!(
                resize_bounds(initial, edge, start, pointer, PhysicalSize::new(100, 100)),
                Bounds {
                    position: PhysicalPosition::new(x, y),
                    size: PhysicalSize::new(width, height),
                },
                "{edge:?}",
            );
        }
    }

    #[test]
    fn fallback_clamps_to_the_minimum_and_anchors_the_opposite_corner() {
        let initial = Bounds {
            position: PhysicalPosition::new(100, 200),
            size: PhysicalSize::new(300, 400),
        };
        let start = PhysicalPosition::new(500, 600);
        let minimum = PhysicalSize::new(280, 350);
        for (edge, pointer, position) in [
            (
                ResizeEdge::NorthWest,
                PhysicalPosition::new(900, 900),
                PhysicalPosition::new(120, 250),
            ),
            (
                ResizeEdge::SouthEast,
                PhysicalPosition::new(0, 0),
                initial.position,
            ),
        ] {
            assert_eq!(
                resize_bounds(initial, edge, start, pointer, minimum),
                Bounds {
                    position,
                    size: minimum
                },
            );
        }
    }
}
