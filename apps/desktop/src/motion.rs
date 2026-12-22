use crate::AppWindow;

/// The desktop preference for instant opacity transitions.
#[derive(Default)]
pub(crate) struct MotionPolicy {
    reduce_motion: bool,
}

impl MotionPolicy {
    fn from_preference(preference: Option<bool>) -> Self {
        Self {
            reduce_motion: preference.unwrap_or(false),
        }
    }

    /// Updates the shared window preference without waiting for an external process.
    pub(crate) fn refresh(ui: &AppWindow) {
        if cfg!(any(test, feature = "test-support")) {
            ui.set_reduce_motion(Self::default().reduce_motion);
            return;
        }
        #[cfg(any(target_os = "windows", target_os = "macos"))]
        ui.set_reduce_motion(
            Self::from_preference(crate::panel_windows::reduce_motion()).reduce_motion,
        );

        #[cfg(target_os = "linux")]
        {
            use slint::ComponentHandle;

            let weak = ui.as_weak();
            // A missing or stalled gsettings must never delay the first frame.
            let _ = std::thread::Builder::new().spawn(move || {
                let policy = Self::from_preference(gnome_preference());
                let _ = weak
                    .upgrade_in_event_loop(move |ui| ui.set_reduce_motion(policy.reduce_motion));
            });
        }
    }
}

#[cfg(target_os = "linux")]
fn gnome_preference() -> Option<bool> {
    let output = std::process::Command::new("gsettings")
        .args(["get", "org.gnome.desktop.interface", "enable-animations"])
        .output()
        .ok()?;
    parse_animations(output.status.success(), &output.stdout)
}

#[cfg(any(test, target_os = "linux"))]
fn parse_animations(success: bool, stdout: &[u8]) -> Option<bool> {
    match (success, stdout.trim_ascii()) {
        (true, b"false") => Some(true),
        (true, b"true") => Some(false),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_reduce_motion_preserves_appkit_boolean_and_defaults_off() {
        assert!(MotionPolicy::from_preference(Some(true)).reduce_motion);
        assert!(!MotionPolicy::from_preference(Some(false)).reduce_motion);
        assert!(!MotionPolicy::from_preference(None).reduce_motion);
    }

    #[test]
    fn gnome_requires_a_successful_explicit_false_to_reduce_motion() {
        assert_eq!(parse_animations(true, b"false\n"), Some(true));
        assert_eq!(parse_animations(true, b"true\n"), Some(false));
        assert_eq!(parse_animations(false, b"false"), None);
        assert_eq!(parse_animations(true, b"unexpected"), None);
    }
}
