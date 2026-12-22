use hoshi_controller::convert::unit_f32;
use objc2::{MainThreadMarker, rc::Retained};
use objc2_app_kit::{NSView, NSWindow, NSWindowOrderingMode, NSWindowStyleMask};
use raw_window_handle::RawWindowHandle;

/// Reads the accessibility preference only on the AppKit main thread.
pub(crate) fn reduce_motion() -> Option<bool> {
    let _main_thread = MainThreadMarker::new()?;
    Some(objc2_app_kit::NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion())
}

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
        Some(unit_f32(self.0.alphaValue()))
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
