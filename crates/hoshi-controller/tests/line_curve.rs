use hoshi_controller::{
    Controller, HandleKind, HistoryLabel, InputModifiers, NubIndex, PointerButton, Tool,
};
use hoshi_core::{Color, CurveKind, LineCap, SelectionArea, SelectionMode, geometry::Point};

fn controller() -> Controller {
    let mut c = Controller::new(160, 128).unwrap();
    c.set_tool(Tool::LineCurve).unwrap();
    c
}
fn drag(c: &mut Controller, start: (f64, f64), end: (f64, f64)) {
    c.pointer_down(start.0, start.1).unwrap();
    c.pointer_move(end.0, end.1).unwrap();
    c.pointer_up().unwrap();
}
fn draw(c: &mut Controller) {
    drag(c, (20., 40.), (110., 40.));
}
fn points(c: &Controller) -> [Point; 4] {
    c.document().active_line().unwrap().points
}

#[test]
fn release_leaves_ordered_handles_and_no_history() {
    let mut c = controller();
    draw(&mut c);
    let line = c.document().active_line().unwrap();
    assert_eq!(
        line.points,
        [20., 50., 80., 110.].map(|x| Point::new(x, 40.))
    );
    assert_eq!(line.color, c.primary_color());
    assert_eq!(
        (line.kind, line.start_cap, line.end_cap),
        (CurveKind::Straight, LineCap::Flat, LineCap::Flat)
    );
    let handles = c.handle_positions();
    let mut expected = vec![];
    for (index, p) in [
        NubIndex::Start,
        NubIndex::First,
        NubIndex::Second,
        NubIndex::End,
    ]
    .into_iter()
    .zip(line.points)
    {
        expected.push((HandleKind::Nub(index), p.x, p.y));
    }
    expected.push((HandleKind::Move, 20., 16.));
    assert_eq!(
        handles
            .iter()
            .map(|h| (h.kind, h.x, h.y))
            .collect::<Vec<_>>(),
        expected
    );
    assert_eq!(c.document().undo_len(), 0);
}

#[test]
fn secondary_drag_updates_with_shift_and_alt() {
    let mut c = controller();
    c.pointer_down_with_button(60., 60., PointerButton::Secondary)
        .unwrap();
    c.pointer_move(100., 72.).unwrap();
    assert_eq!(
        c.document().active_line().unwrap().color,
        c.secondary_color()
    );
    c.set_input_modifiers(InputModifiers {
        shift: true,
        ..Default::default()
    })
    .unwrap();
    let [start, _, _, end] = points(&c);
    assert_eq!(start, Point::new(60., 60.));
    assert!(((end.y - 60.).atan2(end.x - 60.).to_degrees() - 15.).abs() < 1e-9);
    c.set_input_modifiers(InputModifiers {
        alt: true,
        ..Default::default()
    })
    .unwrap();
    c.pointer_up().unwrap();
    assert_eq!(points(&c)[0], Point::new(20., 48.));
    assert_eq!(points(&c)[3], Point::new(100., 72.));
}

#[test]
fn nub_drag_preserves_other_points_and_style_changes_redraw() {
    let mut c = controller();
    draw(&mut c);
    let mut expected = points(&c);
    drag(&mut c, (52., 40.), (52., 75.));
    expected[1].y = 75.;
    assert_eq!(points(&c), expected);
    let before = c.document().composite(true);
    let mut settings = c.settings();
    settings.line.kind = CurveKind::Bezier;
    c.set_settings(settings).unwrap();
    assert_ne!(before, c.document().composite(true));
    assert_eq!(points(&c), expected);
    assert_eq!(c.document().active_line().unwrap().kind, CurveKind::Bezier);
    settings.line.start_cap = LineCap::Arrow;
    settings.antialias = false;
    c.set_settings(settings).unwrap();
    c.set_stroke_width_pixels(5.).unwrap();
    let line = c.document().active_line().unwrap();
    assert_eq!(line.start_cap, LineCap::Arrow);
    assert_eq!(line.width, 5.);
    assert!(!line.rendering.antialias);
    assert_eq!(c.document().undo_len(), 0);
}

#[test]
fn move_handle_and_bounds_translate_every_point() {
    for (x, y) in [(20., 16.), (65., 40.), (65., 46.)] {
        let mut c = controller();
        draw(&mut c);
        let original = points(&c);
        c.pointer_down(x, y).unwrap();
        c.pointer_move(x + 3., y + 2.).unwrap();
        c.pointer_move(x + 6., y + 15.).unwrap();
        c.pointer_up().unwrap();
        assert_eq!(points(&c), original.map(|p| p.translated(6., 15.)));
        assert_eq!(c.document().undo_len(), 0);
    }
}

#[test]
fn finish_switch_capture_loss_and_click_away_commit_once() {
    for action in ["finish", "switch", "capture", "outside"] {
        let mut c = controller();
        draw(&mut c);
        match action {
            "finish" => {
                assert!(c.commit().unwrap());
                assert!(!c.commit().unwrap());
            }
            "switch" => c.set_tool(Tool::Brush).unwrap(),
            "capture" => {
                c.pointer_down(20., 40.).unwrap();
                c.pointer_move(22., 45.).unwrap();
                c.cancel_pointer().unwrap();
            }
            _ => c.pointer_down(30., 90.).unwrap(),
        }
        assert!(c.document().active_line().is_none());
        if action == "outside" {
            c.pointer_move(90., 90.).unwrap();
            c.pointer_up().unwrap();
            assert_eq!(points(&c)[0], Point::new(30., 90.));
        }
        assert_eq!(c.document().undo_len(), 1);
        assert_eq!(c.history_steps()[1].label, HistoryLabel::LineCurve);
    }
}

#[test]
fn click_and_retracted_drag_leave_no_edit() {
    let mut c = controller();
    c.pointer_down(20., 40.).unwrap();
    c.pointer_up().unwrap();
    assert!(c.document().active_line().is_none());
    c.pointer_down(20., 40.).unwrap();
    c.pointer_move(20., 80.).unwrap();
    assert!(c.document().active_line().is_some());
    c.pointer_move(20., 40.).unwrap();
    c.pointer_up().unwrap();
    assert!(!c.commit().unwrap());
    assert_eq!(c.document().undo_len(), 0);
}

#[test]
fn selection_clips_committed_pixels() {
    let mut c = controller();
    c.select(
        SelectionArea::Rectangle {
            x: 45.,
            y: 30.,
            width: 30.,
            height: 20.,
        },
        SelectionMode::Replace,
    )
    .unwrap();
    draw(&mut c);
    assert!(c.commit().unwrap());
    let pixels = c.document().layers()[0].pixels();
    assert_ne!(pixels.get(60, 40), Color::TRANSPARENT);
    assert_eq!(pixels.get(44, 40), Color::TRANSPARENT);
    assert_eq!(pixels.get(75, 40), Color::TRANSPARENT);
}

#[test]
fn failed_click_away_keeps_the_line_for_retry() {
    crate::support::run_isolated(
        "line_curve::failed_click_away_keeps_the_line_for_retry",
        || {
            let mut c = controller();
            draw(&mut c);
            let preview = c.document().active_line();
            let reservation = hoshi_core::MemoryReservation::new(
                hoshi_core::memory_budget() - hoshi_core::memory_usage(),
            )
            .unwrap();
            assert_eq!(
                c.pointer_down(30., 90.),
                Err(hoshi_controller::ControllerError::Core(
                    hoshi_core::Error::MemoryLimit
                ))
            );
            drop(reservation);
            assert_eq!(c.document().active_line(), preview);
            assert_eq!(c.document().undo_len(), 0);
            assert!(!c.is_dragging());
            assert!(c.commit().unwrap());
            assert_eq!(c.document().undo_len(), 1);
        },
    );
}

fn assert_points(c: &Controller, expected: [Point; 4]) {
    for (p, q) in points(c).into_iter().zip(expected) {
        assert!((p.x - q.x).hypot(p.y - q.y) < 1e-9, "{p:?} != {q:?}");
    }
}

fn rotated_line(degrees: f64) -> [Point; 4] {
    let (sin, cos) = degrees.to_radians().sin_cos();
    [-45., -15., 15., 45.].map(|d| Point::new(65. + d * cos, 40. + d * sin))
}

#[test]
fn secondary_drag_rotates_about_nub_bounds() {
    let mut c = controller();
    draw(&mut c);
    drag(&mut c, (50., 40.), (50., 80.));
    let original = points(&c);
    c.pointer_down_with_button(110., 60., PointerButton::Secondary)
        .unwrap();
    c.pointer_move(65., 105.).unwrap();
    assert_points(
        &c,
        original.map(|p| Point::new(65. - (p.y - 60.), 60. + (p.x - 65.))),
    );
    c.pointer_up().unwrap();
    assert_eq!(c.document().undo_len(), 0);
}

#[test]
fn shift_snaps_total_drag_angle() {
    let mut c = controller();
    draw(&mut c);
    c.pointer_down_with_button(110., 40., PointerButton::Secondary)
        .unwrap();
    c.set_input_modifiers(InputModifiers {
        shift: true,
        ..Default::default()
    })
    .unwrap();
    for degrees in [22_f64, 50.] {
        let (sin, cos) = degrees.to_radians().sin_cos();
        c.pointer_move(65. + 45. * cos, 40. + 45. * sin).unwrap();
    }
    assert_points(&c, rotated_line(45.));
}

#[test]
fn secondary_click_away_commits_and_draws_in_secondary() {
    let mut c = controller();
    draw(&mut c);
    c.pointer_down_with_button(10., 90., PointerButton::Secondary)
        .unwrap();
    c.pointer_move(80., 90.).unwrap();
    c.pointer_up().unwrap();
    assert_eq!(c.document().undo_len(), 1);
    assert_eq!(
        c.document().active_line().unwrap().color,
        c.secondary_color()
    );
    assert_eq!(points(&c)[0], Point::new(10., 90.));
}

#[test]
fn keyboard_transforms_share_one_commit() {
    let mut c = controller();
    c.keyboard_transform(1, 0, false, false).unwrap();
    assert!(c.document().active_line().is_none());
    draw(&mut c);
    c.keyboard_transform(1, 0, true, false).unwrap();
    assert_points(&c, rotated_line(1.));
    c.set_input_modifiers(InputModifiers {
        shift: true,
        ..Default::default()
    })
    .unwrap();
    c.keyboard_transform(0, -1, true, false).unwrap();
    assert_points(&c, rotated_line(-14.));
    c.keyboard_transform(-1, 0, false, false).unwrap();
    c.keyboard_transform(0, 1, false, true).unwrap();
    assert_points(&c, rotated_line(-14.).map(|p| p.translated(-1., 10.)));
    assert_eq!(c.document().undo_len(), 0);
    assert!(c.commit().unwrap());
    assert_eq!(c.document().undo_len(), 1);
}

#[test]
fn keyboard_rotation_rebases_secondary_drag() {
    let mut c = controller();
    draw(&mut c);
    c.pointer_down_with_button(110., 40., PointerButton::Secondary)
        .unwrap();
    c.pointer_move(65., 85.).unwrap();
    c.keyboard_transform(1, 0, true, false).unwrap();
    assert_points(&c, rotated_line(91.));
    c.pointer_move(65., 85.).unwrap();
    assert_points(&c, rotated_line(91.));
    c.pointer_move(20., 40.).unwrap();
    assert_points(&c, rotated_line(181.));
}
