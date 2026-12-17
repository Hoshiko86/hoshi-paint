//! Native snapshots of the same name search and palette in both floating hosts.
use hoshi_desktop::create_app_with_palette_root;
use slint::{ComponentHandle, LogicalPosition, LogicalSize};
use std::time::Duration;

/// Snapshot directory: `HOSHI_SMOKE_SNAPSHOT_DIR` (set by `cargo xtask test
/// smoke`), else `target/`. Created if missing so a fresh checkout works.
fn snapshot_path(name: &str) -> std::path::PathBuf {
    let dir = std::path::PathBuf::from(
        std::env::var_os("HOSHI_SMOKE_SNAPSHOT_DIR").unwrap_or_else(|| "target".into()),
    );
    std::fs::create_dir_all(&dir).unwrap();
    dir.join(name)
}
fn save(window: &slint::Window, name: &str) {
    let pixels = window.take_snapshot().unwrap();
    image::save_buffer(
        snapshot_path(name),
        pixels.as_bytes(),
        pixels.width(),
        pixels.height(),
        image::ColorType::Rgba8,
    )
    .unwrap();
}

pub fn main() -> Result<(), Box<dyn std::error::Error>> {
    let app = create_app_with_palette_root(None)?;
    app.colors.invoke_set_expanded(true);
    app.ui.window().set_size(LogicalSize::new(1120., 760.));
    app.colors.window().set_size(LogicalSize::new(640., 950.));
    let weak = app.ui.as_weak();
    slint::Timer::single_shot(Duration::from_millis(200), move || {
        let ui = weak.upgrade().unwrap();
        ui.invoke_pointer_down(50., 60.);
        ui.invoke_pointer_move(270., 230.);
        ui.invoke_pointer_up(270., 230.);
        ui.invoke_show_colors();
        app.colors.invoke_choose_named_color("RebeccaPurple".into());
        save(app.colors.window(), "spike-color-library-floating.png");
        let preview = app.controller.borrow().document().active_shape();
        let position = LogicalPosition::new(
            app.colors.get_name_input_left() + 12.,
            app.colors.get_name_input_top() + 14.,
        );
        use slint::platform::{PointerEventButton, WindowEvent};
        app.colors
            .window()
            .dispatch_event(WindowEvent::PointerPressed {
                position,
                button: PointerEventButton::Left,
            });
        app.colors
            .window()
            .dispatch_event(WindowEvent::PointerReleased {
                position,
                button: PointerEventButton::Left,
            });
        app.colors.window().dispatch_event(WindowEvent::KeyPressed {
            text: "blue".into(),
        });
        app.colors
            .window()
            .dispatch_event(WindowEvent::KeyReleased {
                text: "blue".into(),
            });
        save(app.colors.window(), "spike-color-library-suggestions.png");
        ui.invoke_close_colors();
        ui.set_in_window_panels(true);
        ui.invoke_layout_panels();
        ui.invoke_set_colors_expanded(true);
        ui.set_colors_float(ui.get_colors_float_preferred());
        ui.invoke_show_colors();
        assert!(ui.get_colors_float_visible());
        save(ui.window(), "spike-color-library-in-window.png");
        assert_eq!(app.controller.borrow().document().active_shape(), preview);
        assert_eq!(app.controller.borrow().document().undo_len(), 0);
        ui.invoke_close_tools();
        ui.invoke_close_history();
        ui.invoke_close_layers();
        ui.invoke_hide_colors();
        ui.hide().unwrap();
        println!("PASS: both floating palettes share state; name search preserves editable shape");
    });
    app.ui.run()?;
    Ok(())
}
