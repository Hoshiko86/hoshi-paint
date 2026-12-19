use hoshi_controller::{Color, Controller, FillPattern, HistoryLabel, PointerButton, Tool};

const PRIMARY: Color = Color::rgba(23, 42, 77, 255);
const SECONDARY: Color = Color::rgba(210, 100, 20, 255);

fn pencil(width: u32, height: u32) -> Controller {
    let mut c = Controller::new(width, height).unwrap();
    c.set_tool(Tool::Pencil).unwrap();
    c.set_primary_color(PRIMARY).unwrap();
    c.set_secondary_color(SECONDARY).unwrap();
    c
}

#[test]
fn diagonal_paints_only_the_eleven_primary_pixels_and_undo_restores_the_canvas() {
    let mut c = pencil(12, 12);
    let before = c.document().composite(false);
    c.pointer_down(0., 0.).unwrap();
    c.pointer_move(10., 10.).unwrap();
    assert_eq!(c.document().composite(false), before);
    assert_eq!(c.document().undo_len(), 0);
    c.pointer_up().unwrap();

    let mut expected = before.clone();
    for i in 0..=10 {
        expected[i * 12 + i] = PRIMARY;
    }
    assert_eq!(c.document().composite(false), expected);
    assert_eq!(c.document().undo_len(), 1);
    assert_eq!(
        c.history_steps().last().unwrap().label,
        HistoryLabel::Pencil
    );
    assert!(c.undo().unwrap());
    assert_eq!(c.document().composite(false), before);
}

#[test]
fn shallow_right_drag_paints_exactly_three_secondary_pixels() {
    let mut c = pencil(3, 2);
    c.pointer_down_with_button(0., 0., PointerButton::Secondary)
        .unwrap();
    c.pointer_move(2., 1.).unwrap();
    c.pointer_up().unwrap();
    let clear = Color::TRANSPARENT;
    assert_eq!(
        c.document().composite(false),
        [SECONDARY, clear, clear, clear, SECONDARY, SECONDARY]
    );
}

#[test]
fn fast_drag_ignores_brush_settings_and_turns_without_smoothing() {
    let mut c = pencil(101, 5);
    c.set_brush_width(40.).unwrap();
    c.set_brush_hardness(0).unwrap();
    c.set_brush_spacing(300).unwrap();
    c.set_brush_fill(FillPattern::Horizontal);
    c.set_antialiasing(true).unwrap();
    c.set_path_smoothing(true);
    let settings = c.brush_settings();
    c.pointer_down(100.9, 3.1).unwrap();
    c.pointer_move(0.1, 3.9).unwrap();
    c.pointer_move(0.1, 1.1).unwrap();
    let mut expected = vec![Color::TRANSPARENT; 505];
    expected[303..404].fill(PRIMARY);
    expected[101] = PRIMARY;
    expected[202] = PRIMARY;
    assert_eq!(c.composite(), expected);
    c.pointer_up().unwrap();
    assert_eq!(c.document().composite(false), expected);
    assert_eq!(c.document().undo_len(), 1);
    assert_eq!(c.brush_settings(), settings);
}

#[test]
fn single_click_snaps_to_the_containing_pixel_and_keeps_brush_history_distinct() {
    let mut c = pencil(2, 2);
    c.pointer_down(0.99, 1.99).unwrap();
    c.pointer_up().unwrap();
    let clear = Color::TRANSPARENT;
    assert_eq!(
        c.document().composite(false),
        [clear, clear, PRIMARY, clear]
    );
    c.set_tool(Tool::Brush).unwrap();
    c.set_brush_width(1.).unwrap();
    c.set_antialiasing(false).unwrap();
    c.pointer_down(1.5, 0.5).unwrap();
    c.pointer_up().unwrap();
    assert_eq!(c.document().undo_len(), 2);
    assert_eq!(c.history_steps().last().unwrap().label, HistoryLabel::Brush);
}
