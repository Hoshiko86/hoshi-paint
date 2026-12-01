//! Native ownership for floating panel windows (ADR 0008).
use slint::Window;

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

/// Links two live native windows after the panel is shown.
pub(crate) fn attach(panel: &Window, main: &Window) {
    if FLOATING == FloatingMode::InWindow || is_attached(panel, main) {
        return;
    }
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    let _ = with_pair(panel, main, |pair| pair.attach());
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
            GW_OWNER, GWL_EXSTYLE, GWLP_HWNDPARENT, GetWindow, GetWindowLongPtrW, IsWindowVisible,
            SW_HIDE, SW_SHOWNA, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
            SWP_NOZORDER, SetWindowLongPtrW, SetWindowPos, ShowWindow, WS_EX_APPWINDOW,
            WS_EX_TOOLWINDOW,
        },
    };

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
    use objc2_app_kit::{NSView, NSWindow, NSWindowOrderingMode};
    use raw_window_handle::RawWindowHandle;

    pub(super) struct Pair {
        panel: Retained<NSWindow>,
        main: Retained<NSWindow>,
    }

    impl Pair {
        pub(super) fn new(panel: RawWindowHandle, main: RawWindowHandle) -> Option<Self> {
            let (RawWindowHandle::AppKit(panel), RawWindowHandle::AppKit(main)) = (panel, main)
            else {
                return None;
            };
            let _main_thread = MainThreadMarker::new()?;
            // SAFETY: Both non-null NSView pointers come from live Slint window handles,
            // borrowed on the AppKit main thread. window() retains the containing NSWindow.
            let panel = unsafe { panel.ns_view.cast::<NSView>().as_ref() }.window()?;
            // SAFETY: The live Slint handle supplies an NSView on this AppKit main thread.
            let main = unsafe { main.ns_view.cast::<NSView>().as_ref() }.window()?;
            (Retained::as_ptr(&panel) != Retained::as_ptr(&main)).then_some(Self { panel, main })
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
}
