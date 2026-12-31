use hoshi_controller::{
    Controller, ControllerError, HandleKind, HandlePoint, HistoryLabel, InputModifiers, NubIndex,
    PointerButton, Tool,
};
use hoshi_core::{
    Color, Gradient, GradientKind, GradientMode, GradientRepeat, PixelStore, SelectionArea,
    SelectionMode, geometry::Point,
};

fn controller() -> Controller {
    let mut c = Controller::new(64, 32).unwrap();
    c.set_tool(Tool::Gradient).unwrap();
    c
}

fn draw(c: &mut Controller, button: PointerButton) {
    c.pointer_down_with_button(4., 16., button).unwrap();
    c.pointer_move(60., 16.).unwrap();
    c.pointer_up().unwrap();
}

fn live(c: &Controller) -> Gradient {
    c.document().active_gradient().unwrap()
}

#[test]
fn button_orders_colors_and_release_leaves_two_viewport_nubs() {
    for button in [PointerButton::Primary, PointerButton::Secondary] {
        let mut c = controller();
        draw(&mut c, button);
        let colors = match button {
            PointerButton::Primary => [c.primary_color(), c.secondary_color()],
            PointerButton::Secondary => [c.secondary_color(), c.primary_color()],
        };
        assert_eq!(
            live(&c),
            Gradient {
                start: Point::new(4., 16.),
                end: Point::new(60., 16.),
                kind: GradientKind::Linear,
                repeat: GradientRepeat::None,
                mode: GradientMode::Color,
                colors,
            }
        );
        assert_eq!(c.document().undo_len(), 0);
        for zoom in [1., 2.] {
            c.zoom_at(0., 0., zoom).unwrap();
            assert_eq!(
                c.handle_positions(),
                [
                    HandlePoint {
                        x: 4. * zoom,
                        y: 16. * zoom,
                        kind: HandleKind::Nub(NubIndex::Start)
                    },
                    HandlePoint {
                        x: 60. * zoom,
                        y: 16. * zoom,
                        kind: HandleKind::Nub(NubIndex::End)
                    },
                ]
            );
        }
    }
}

#[test]
fn off_canvas_click_cancels_on_release() {
    let mut c = controller();
    c.pointer_down(-5., 16.).unwrap();
    assert_eq!(live(&c).start, Point::new(-5., 16.));
    assert_eq!(live(&c).end, live(&c).start);
    c.pointer_up().unwrap();
    assert!(c.document().active_gradient().is_none());
    assert!(c.handle_positions().is_empty());
    assert_eq!(c.document().undo_len(), 0);
}

fn swap(c: &mut Controller) {
    c.pointer_down_with_button(4., 16., PointerButton::Secondary)
        .unwrap();
    assert!(!c.is_dragging());
    c.pointer_up().unwrap();
}

#[test]
fn drag_one_nub_and_swap_twice_without_starting_a_drag() {
    let mut c = controller();
    draw(&mut c, PointerButton::Primary);
    let original = live(&c);
    c.pointer_down(60., 16.).unwrap();
    c.pointer_move(45., 12.).unwrap();
    c.pointer_up().unwrap();
    let moved = Gradient {
        end: Point::new(45., 12.),
        ..original
    };
    assert_eq!(live(&c), moved);
    swap(&mut c);
    assert_eq!(live(&c).colors, [c.secondary_color(), c.primary_color()]);
    swap(&mut c);
    assert_eq!(live(&c), moved);
    assert_eq!(c.document().undo_len(), 0);
}

#[test]
fn equal_colors_retain_roles_across_swap_and_live_style_changes() {
    for button in [PointerButton::Primary, PointerButton::Secondary] {
        let mut c = controller();
        c.set_secondary_color(c.primary_color()).unwrap();
        draw(&mut c, button);
        let original = live(&c);
        swap(&mut c);
        let mut settings = c.settings();
        settings.gradient.kind = GradientKind::Radial;
        settings.gradient.repeat = GradientRepeat::Wrapped;
        settings.gradient.mode = GradientMode::Transparency;
        c.set_settings(settings).unwrap();
        let ink = Color::rgba(20, 80, 90, 100);
        c.set_primary_color(ink).unwrap();
        let colors = match button {
            PointerButton::Primary => [c.secondary_color(), ink],
            PointerButton::Secondary => [ink, c.secondary_color()],
        };
        assert_eq!(
            live(&c),
            Gradient {
                colors,
                kind: GradientKind::Radial,
                repeat: GradientRepeat::Wrapped,
                mode: GradientMode::Transparency,
                ..original
            }
        );
    }
}

#[test]
fn shift_preserves_length_about_the_fixed_endpoint() {
    let mut c = controller();
    c.set_input_modifiers(InputModifiers {
        shift: true,
        ..Default::default()
    })
    .unwrap();
    c.pointer_down(0., 0.).unwrap();
    for (y, angle) in [(1., 0.), (9., 45.)] {
        c.pointer_move(10., y).unwrap();
        let p = live(&c).end;
        assert!((p.y.atan2(p.x).to_degrees() - angle).abs() < 1e-9);
        assert!((p.x.hypot(p.y) - 10_f64.hypot(y)).abs() < 1e-9);
    }
    c.pointer_up().unwrap();
    let end = live(&c).end;
    c.pointer_down(0., 0.).unwrap();
    c.pointer_move(end.x + 10., end.y + 1.).unwrap();
    c.pointer_up().unwrap();
    assert_eq!(live(&c).end, end);
    let start = live(&c).start;
    assert!((start.x - end.x - 10_f64.hypot(1.)).abs() < 1e-9);
    assert!((start.y - end.y).abs() < 1e-9);
}

#[test]
fn shift_updates_a_stationary_pointer_while_drawing() {
    let mut c = controller();
    c.pointer_down(0., 0.).unwrap();
    c.pointer_move(10., 1.).unwrap();
    let free = live(&c);
    assert_eq!(free.end, Point::new(10., 1.));

    c.set_aspect_lock(true).unwrap();
    assert_eq!(live(&c).start, free.start);
    assert!((live(&c).end.x - 10_f64.hypot(1.)).abs() < 1e-9);
    assert_eq!(live(&c).end.y, 0.);
    c.set_aspect_lock(false).unwrap();
    assert_eq!(live(&c), free);
}

#[test]
fn shift_updates_a_stationary_nub_drag() {
    let mut c = controller();
    draw(&mut c, PointerButton::Primary);
    c.pointer_down(4., 16.).unwrap();
    c.pointer_move(50., 17.).unwrap();
    let free = live(&c);
    assert_eq!(free.start, Point::new(50., 17.));

    c.set_aspect_lock(true).unwrap();
    assert_eq!(live(&c).end, free.end);
    assert!((free.end.x - live(&c).start.x - 10_f64.hypot(1.)).abs() < 1e-9);
    assert!((live(&c).start.y - free.end.y).abs() < 1e-9);
    c.set_aspect_lock(false).unwrap();
    assert_eq!(live(&c), free);
}

#[test]
fn shift_without_a_drag_preserves_the_live_gradient_and_history() {
    let mut c = controller();
    c.pointer_down(0., 0.).unwrap();
    c.pointer_move(10., 1.).unwrap();
    c.pointer_up().unwrap();
    let original = live(&c);
    for shift in [true, false] {
        c.set_aspect_lock(shift).unwrap();
        assert_eq!(live(&c), original);
        assert_eq!(c.document().undo_len(), 0);
    }
}

#[test]
fn arrows_translate_both_ends_even_with_secondary_held() {
    let mut c = controller();
    draw(&mut c, PointerButton::Primary);
    c.keyboard_transform(-1, 0, false, false).unwrap();
    assert_eq!(live(&c).start, Point::new(3., 16.));
    assert_eq!(live(&c).end, Point::new(59., 16.));
    c.keyboard_transform(0, 1, true, true).unwrap();
    assert_eq!(live(&c).start, Point::new(3., 26.));
    assert_eq!(live(&c).end, Point::new(59., 26.));
}

#[test]
fn nudge_during_nub_drag_survives_the_next_pointer_move() {
    for (grab, start, end) in [(6., 7., 60.), (58., 4., 63.)] {
        let mut c = controller();
        draw(&mut c, PointerButton::Primary);
        c.pointer_down(grab, 16.).unwrap();
        c.keyboard_transform(0, 1, false, true).unwrap();
        c.pointer_move(grab + 3., 16.).unwrap();
        c.pointer_up().unwrap();
        assert_eq!(live(&c).start, Point::new(start, 26.));
        assert_eq!(live(&c).end, Point::new(end, 26.));
    }
}

#[test]
fn losing_capture_during_temporary_pan_preserves_gradient_nubs_and_history() {
    let mut c = controller();
    draw(&mut c, PointerButton::Primary);
    let original = live(&c);
    c.begin_temporary_pan(20., 10.).unwrap();
    c.pointer_move(25., 15.).unwrap();
    let nubs = c.handle_positions();
    assert_eq!(nubs.len(), 2);
    c.cancel_pointer().unwrap();
    c.pointer_move(30., 20.).unwrap();
    assert_eq!(c.handle_positions(), nubs);
    assert_eq!(live(&c), original);
    assert_eq!(c.document().undo_len(), 0);
}

#[test]
fn finish_escape_and_tool_change_commit_once() {
    for finish in ["commit", "escape", "switch", "interrupt"] {
        let mut c = controller();
        draw(&mut c, PointerButton::Primary);
        match finish {
            "commit" => {
                assert!(c.commit().unwrap());
                assert!(!c.commit().unwrap());
            }
            "escape" => assert!(c.commit().unwrap()),
            "switch" => c.set_tool(Tool::Pencil).unwrap(),
            _ => {
                c.pointer_down(60., 16.).unwrap();
                c.pointer_move(55., 20.).unwrap();
                c.cancel_pointer().unwrap();
            }
        }
        assert!(c.document().active_gradient().is_none());
        assert_eq!(c.document().undo_len(), 1);
        assert_eq!(c.history_steps()[1].label, HistoryLabel::Gradient);
    }
}

#[test]
fn cancel_discards_gradient_and_preserves_redo() {
    let mut c = controller();
    draw(&mut c, PointerButton::Primary);
    assert!(c.commit().unwrap());
    let committed = c.document().layers()[0].pixels().clone();
    assert!(c.undo().unwrap());
    let original = c.document().layers()[0].pixels().clone();
    let undo_len = c.document().undo_len();

    draw(&mut c, PointerButton::Secondary);
    assert!(c.document().active_gradient().is_some());
    c.cancel();
    assert!(c.document().active_gradient().is_none());
    assert_eq!(c.document().layers()[0].pixels(), &original);
    assert_eq!(c.document().undo_len(), undo_len);
    assert!(c.redo().unwrap());
    assert_eq!(c.document().layers()[0].pixels(), &committed);
}

#[test]
fn cancel_discards_gradient_after_failed_commit() {
    crate::support::run_isolated(
        "gradient::cancel_discards_gradient_after_failed_commit",
        || {
            let mut c = controller();
            draw(&mut c, PointerButton::Primary);
            let reservation = hoshi_core::MemoryReservation::new(
                hoshi_core::memory_budget() - hoshi_core::memory_usage(),
            )
            .unwrap();
            assert_eq!(
                c.commit(),
                Err(ControllerError::Core(hoshi_core::Error::MemoryLimit))
            );
            assert!(c.document().active_gradient().is_some());
            c.cancel();
            assert!(c.document().active_gradient().is_none());
            assert_eq!(c.document().undo_len(), 0);
            drop(reservation);

            draw(&mut c, PointerButton::Secondary);
            assert!(c.commit().unwrap());
            assert_eq!(c.document().undo_len(), 1);
        },
    );
}

#[test]
fn click_away_commits_before_starting_another_gradient() {
    let mut c = controller();
    draw(&mut c, PointerButton::Primary);
    c.pointer_down(32., 0.).unwrap();
    assert_eq!(c.document().undo_len(), 1);
    assert_eq!(live(&c).start, Point::new(32., 0.));
    c.pointer_move(32., 32.).unwrap();
    c.pointer_up().unwrap();
    assert!(c.commit().unwrap());
    assert_eq!(c.document().undo_len(), 2);
    assert_eq!(c.history_steps()[2].label, HistoryLabel::Gradient);
}

#[test]
fn staged_export_refuses_a_live_gradient() {
    let mut c = controller();
    draw(&mut c, PointerButton::Primary);
    let pixels = PixelStore::new(64, 32, Color::TRANSPARENT);
    assert!(matches!(
        c.flatten_for_export_with(pixels),
        Err(ControllerError::InvalidInput)
    ));
    assert!(c.document().active_gradient().is_some());
}

#[test]
fn near_nub_drag_and_swap_preserve_the_selection_clip() {
    let mut c = controller();
    c.select(
        SelectionArea::Rectangle {
            x: 10.,
            y: 5.,
            width: 30.,
            height: 20.,
        },
        SelectionMode::Replace,
    )
    .unwrap();
    draw(&mut c, PointerButton::Primary);
    c.pointer_down(61., 16.).unwrap();
    c.pointer_move(51., 16.).unwrap();
    c.pointer_up().unwrap();
    assert_eq!(live(&c).end, Point::new(50., 16.));
    swap(&mut c);
    assert!(c.commit().unwrap());
    let pixels = c.document().layers()[0].pixels();
    assert_eq!(pixels.get(9, 16), Color::TRANSPARENT);
    assert_ne!(pixels.get(20, 16), Color::TRANSPARENT);
    assert_eq!(pixels.get(40, 16), Color::TRANSPARENT);
}

#[test]
fn paste_commits_the_live_gradient_before_either_paste_operation() {
    let pixels = PixelStore::new(4, 4, Color::rgba(200, 40, 60, 255));
    for new_layer in [false, true] {
        let mut c = controller();
        draw(&mut c, PointerButton::Primary);
        let paste = if new_layer {
            c.paste_into_new_layer(&pixels, "new").unwrap();
            HistoryLabel::PasteIntoNewLayer
        } else {
            c.paste(&pixels).unwrap();
            HistoryLabel::Paste
        };
        let doc = c.document();
        assert!(doc.active_gradient().is_none());
        assert_eq!(doc.undo_len(), 2);
        assert_eq!(doc.history_step(1).unwrap().label, HistoryLabel::Gradient);
        assert_eq!(doc.history_step(2).unwrap().label, paste);
    }
}
