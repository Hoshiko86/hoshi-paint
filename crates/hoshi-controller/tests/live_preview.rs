use hoshi_controller::{
    Color, Controller, HandleKind, HistoryLabel, NubIndex, PointerButton, PreviewImage,
    ResizeHandle, ShapeMode, Tool,
};
use hoshi_core::effects::{ParamValue, adjustments, defaults, validate};

#[track_caller]
fn check(c: &mut Controller) {
    for (zoom, w, h) in [(1., 196, 140), (0.25, 49, 35)] {
        c.zoom_at(0., 0., zoom).unwrap();
        let cached = c.cached_viewport_into::<PreviewImage>(w, h, 1.);
        let direct = c.render_viewport_into::<PreviewImage>(w, h, 1.);
        assert_eq!((cached.width, cached.height), (direct.width, direct.height));
        assert!(cached.rgba == direct.rgba, "{:?} at {zoom}", c.tool());
        c.reset_view();
    }
}

fn handle(c: &Controller, kind: HandleKind) -> (f64, f64) {
    let h = c
        .handle_positions()
        .into_iter()
        .find(|h| h.kind == kind)
        .unwrap();
    (h.x, h.y)
}

fn drag(c: &mut Controller, from: (f64, f64), to: (f64, f64), button: PointerButton) {
    c.pointer_down_with_button(from.0, from.1, button).unwrap();
    check(c);
    c.pointer_move((from.0 + to.0) / 2., (from.1 + to.1) / 2.)
        .unwrap();
    assert!(c.document().live_edit_bounds().is_some());
    check(c);
    c.pointer_move(to.0, to.1).unwrap();
    check(c);
    c.pointer_up().unwrap();
    check(c);
}

#[test]
fn cached_session_matches_direct_samples_after_each_step() {
    let mut c = Controller::new(195, 139).unwrap();
    let primary = PointerButton::Primary;
    c.set_brush_width(10.).unwrap();
    c.set_primary_color(Color::rgba(200, 50, 10, 210)).unwrap();
    check(&mut c);
    for tool in [Tool::Brush, Tool::Eraser] {
        c.set_tool(tool).unwrap();
        check(&mut c);
        drag(&mut c, (15., 24.), (171., 121.), primary);
    }

    c.set_tool(Tool::Rectangle).unwrap();
    c.set_shape_mode(ShapeMode::Fill).unwrap();
    check(&mut c);
    drag(&mut c, (18., 12.), (155., 110.), primary);
    let corner = HandleKind::Resize(ResizeHandle::BottomRight);
    let start = handle(&c, corner);
    drag(&mut c, start, (111., 87.), primary);
    c.set_primary_color(Color::rgba(10, 30, 210, 183)).unwrap();
    check(&mut c);
    c.commit().unwrap();
    check(&mut c);

    c.set_tool(Tool::LineCurve).unwrap();
    check(&mut c);
    drag(&mut c, (15., 88.), (177., 90.), primary);
    let nub = handle(&c, HandleKind::Nub(NubIndex::First));
    drag(&mut c, nub, (62., 22.), primary);
    c.commit().unwrap();
    check(&mut c);

    c.select_all().unwrap();
    c.set_tool(Tool::MovePixels).unwrap();
    check(&mut c);
    drag(&mut c, (50., 40.), (61., 51.), primary);
    let start = handle(&c, corner);
    drag(&mut c, start, (165., 116.), primary);
    drag(&mut c, (140., 42.), (156., 91.), PointerButton::Secondary);
    c.commit().unwrap();
    check(&mut c);

    let effect = adjustments()
        .iter()
        .find(|e| e.history_label() == HistoryLabel::BrightnessContrast)
        .unwrap();
    c.begin_effect(effect, defaults(effect.schema())).unwrap();
    check(&mut c);
    let params = validate(effect.schema(), &[ParamValue::Int(40), ParamValue::Int(0)]).unwrap();
    c.set_effect_params(params).unwrap();
    check(&mut c);
    c.cancel_effect();
    check(&mut c);
}
