use hoshi_desktop::{
    ColorPickerWindow, HistoryWindow, LayersWindow, ResizeEdge, ShapePropertiesWindow, ToolsWindow,
    Translations,
};
use i_slint_backend_testing::ElementHandle;
use slint::platform::{PointerEventButton, WindowEvent};
use slint::{ComponentHandle, LogicalPosition, LogicalSize, Window};
use std::{cell::Cell, rc::Rc};

fn click(window: &Window, x: f32, y: f32, button: PointerEventButton) {
    let position = LogicalPosition::new(x, y);
    window.dispatch_event(WindowEvent::PointerPressed { position, button });
    window.dispatch_event(WindowEvent::PointerReleased { position, button });
}

#[test]
fn every_floating_host_routes_header_and_edge_presses_only_with_chrome_enabled() {
    i_slint_backend_testing::init_no_event_loop();

    macro_rules! check_host {
        ($host:ident, $header_x:expr, $close_callback:ident, $close_label:expr) => {{
            let panel = $host::new().unwrap();
            let moved = Rc::new(Cell::new(0));
            let resized = Rc::new(Cell::new(None));
            let resize_pointer = Rc::new(Cell::new(None));
            let closed = Rc::new(Cell::new(0));
            let count = moved.clone();
            panel.on_begin_move(move || count.set(count.get() + 1));
            let edge = resized.clone();
            panel.on_begin_resize(move |value| edge.set(Some(value)));
            let pointer = resize_pointer.clone();
            panel.on_resize_moved(move |x, y| pointer.set(Some(LogicalPosition::new(x, y))));
            let count = closed.clone();
            panel.$close_callback(move || count.set(count.get() + 1));
            let window = panel.window();
            window.set_size(LogicalSize::new(800., 800.));
            panel.show().unwrap();
            let text = panel.global::<Translations>();
            text.set_close_panel("Close panel".into());
            text.set_tools("Tools".into());
            let close = ElementHandle::find_by_accessible_label(&panel, $close_label)
                .next()
                .unwrap();
            let close_position = close.absolute_position();
            let close_size = close.size();
            let header_y = close_position.y + close_size.height / 2.;
            let size = window.size().to_logical(window.scale_factor());
            let (w, h) = (size.width, size.height);
            let edge_cases = [
                (w / 2., 2., ResizeEdge::North),
                (w / 2., h - 2., ResizeEdge::South),
                (w - 2., h / 2., ResizeEdge::East),
                (2., h / 2., ResizeEdge::West),
                (w - 2., 2., ResizeEdge::NorthEast),
                (2., 2., ResizeEdge::NorthWest),
                (w - 2., h - 2., ResizeEdge::SouthEast),
                (2., h - 2., ResizeEdge::SouthWest),
            ];

            for chrome in [false, true] {
                panel.set_window_chrome(chrome);
                window.dispatch_event(WindowEvent::PointerMoved {
                    position: LogicalPosition::new($header_x, header_y),
                });
                click(window, $header_x, header_y, PointerEventButton::Right);
                assert_eq!(
                    moved.get(),
                    0,
                    concat!(stringify!($host), " at line {} chrome={}"),
                    line!(),
                    chrome
                );
                click(window, $header_x, header_y, PointerEventButton::Left);
                assert_eq!(
                    moved.get(),
                    u32::from(chrome),
                    concat!(stringify!($host), " at line {} chrome={}"),
                    line!(),
                    chrome
                );
                click(
                    window,
                    close_position.x + close_size.width / 2.,
                    header_y,
                    PointerEventButton::Left,
                );
                assert_eq!(
                    closed.get(),
                    if chrome { 2 } else { 1 },
                    concat!(stringify!($host), " at line {} chrome={}"),
                    line!(),
                    chrome
                );
                assert_eq!(
                    moved.get(),
                    u32::from(chrome),
                    concat!(stringify!($host), " at line {} chrome={}"),
                    line!(),
                    chrome
                );
                for (x, y, edge) in edge_cases {
                    resized.set(None);
                    resize_pointer.set(None);
                    click(window, x, y, PointerEventButton::Right);
                    assert_eq!(
                        resized.get(),
                        None,
                        concat!(stringify!($host), " at line {} chrome={}"),
                        line!(),
                        chrome
                    );
                    let position = LogicalPosition::new(x, y);
                    let button = PointerEventButton::Left;
                    assert_eq!(resize_pointer.get(), None);
                    window.dispatch_event(WindowEvent::PointerPressed { position, button });
                    assert_eq!(resize_pointer.get(), chrome.then_some(position), "{edge:?}");
                    let next = LogicalPosition::new(x + 9., y + 7.);
                    window.dispatch_event(WindowEvent::PointerMoved { position: next });
                    assert_eq!(resize_pointer.get(), chrome.then_some(next), "{edge:?}");
                    window.dispatch_event(WindowEvent::PointerReleased {
                        position: next,
                        button,
                    });
                    assert_eq!(
                        resized.get(),
                        chrome.then_some(edge),
                        concat!(stringify!($host), " at line {} chrome={}"),
                        line!(),
                        chrome
                    );
                }
            }
        }};
    }

    check_host!(ColorPickerWindow, 400., on_close_picker, "Close panel");
    check_host!(HistoryWindow, 400., on_close_panel, "Close panel");
    check_host!(LayersWindow, 400., on_close_panel, "Close panel");
    check_host!(ShapePropertiesWindow, 400., on_close_panel, "Close panel");
    check_host!(ToolsWindow, 22., on_close_panel, "Close panel Tools");
}
