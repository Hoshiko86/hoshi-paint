use hoshi_desktop::create_app_with_colors;
use slint::{ComponentHandle, LogicalSize};

#[test]
fn more_less_changes_floating_width() {
    use hoshi_desktop::Translations;
    use i_slint_backend_testing::ElementHandle;
    slint::platform::set_platform(Box::new(i_slint_backend_testing::TestingBackend::new(
        i_slint_backend_testing::TestingBackendOptions {
            mock_time: true,
            threading: false,
            renderer_name: Some("software".into()),
        },
    )))
    .unwrap();
    let (ui, state, picker) = create_app_with_colors().unwrap();
    ui.window().set_size(LogicalSize::new(2000., 1200.));
    ui.show().unwrap();
    ui.set_in_window_panels(true);
    ui.invoke_show_colors();
    ui.window().take_snapshot().unwrap();
    let compact = ui.get_colors_host_width();
    for expanded in [true, false] {
        let text = ui.global::<Translations>();
        let label = if expanded {
            text.get_colors_more()
        } else {
            text.get_colors_less()
        };
        ElementHandle::find_by_accessible_label(&ui, &label)
            .next()
            .unwrap()
            .mock_single_click(slint::platform::PointerEventButton::Left);
        ui.window().take_snapshot().unwrap();
        assert_eq!(ui.get_colors_expanded(), expanded);
        assert_eq!(picker.get_expanded(), expanded);
        if expanded {
            assert!(ui.get_colors_host_width() > compact);
        } else {
            assert_eq!(ui.get_colors_host_width(), compact);
        }
        assert_eq!(state.borrow().document().undo_len(), 0);
    }
    picker.hide().unwrap();
    ui.hide().unwrap();
}
