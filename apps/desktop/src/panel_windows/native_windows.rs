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
        let (RawWindowHandle::Win32(panel), RawWindowHandle::Win32(main)) = (panel, main) else {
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
