use hoshi_core::geometry::{Frame, Point, ResizeConstraints, ResizeHandle};
use hoshi_core::{Color, Shape, ShapeKind, ShapeStyle};

fn frame(angle: i32) -> Frame {
    let mut shape = Shape::new(
        ShapeKind::Rectangle,
        40,
        50,
        80,
        40,
        ShapeStyle::Fill(Color::rgba(0, 0, 0, 255)),
    );
    shape.rotation_degrees = angle;
    Frame::from_shape(shape)
}

#[test]
fn every_handle_preserves_its_anchor_or_center_at_arbitrary_rotations() {
    for angle in [0, 37, 90, 183] {
        for handle in ResizeHandle::ALL {
            for from_center in [false, true] {
                for preserve_aspect in [false, true] {
                    let original = frame(angle);
                    let grab = original.handle(handle);
                    let (sx, sy) = handle.signs();
                    let movement = original.vector_to_document(Point::new(sx * 20., sy * 10.));
                    let resized = original.resized(
                        handle,
                        grab,
                        grab.translated(movement.x, movement.y),
                        ResizeConstraints {
                            from_center,
                            preserve_aspect,
                        },
                    );
                    if from_center {
                        assert!(resized.center.distance(original.center) < 1e-9);
                    } else {
                        let opposite = ResizeHandle::ALL[(handle.index() + 4) % 8];
                        assert!(
                            resized.handle(opposite).distance(original.handle(opposite)) < 1e-9
                        );
                    }
                    if preserve_aspect {
                        assert!((resized.width / resized.height - 2.).abs() < 0.04);
                    }
                }
            }
        }
    }
}

#[test]
fn crossing_handles_mirrors_local_geometry_without_accumulating_flips() {
    let original = frame(37);
    let handle = ResizeHandle::BottomRight;
    let fixed = original.handle(ResizeHandle::TopLeft);
    let delta = original.vector_to_document(Point::new(-30., -20.));
    let pointer = fixed.translated(delta.x, delta.y);
    let resized = original.resized(
        handle,
        original.handle(handle),
        pointer,
        ResizeConstraints::default(),
    );
    assert!(resized.flip_horizontal && resized.flip_vertical);
    assert_eq!((resized.width, resized.height), (30., 20.));
    let local = Point::new(7., -4.);
    let restored = resized.prepare().to_local(resized.local_to_document(local));
    assert!(local.distance(restored) < 1e-9);
    let unchanged = original.resized(
        handle,
        original.handle(handle),
        original.handle(handle),
        ResizeConstraints::default(),
    );
    assert!(!unchanged.flip_horizontal && !unchanged.flip_vertical);
}

#[test]
fn rotation_about_custom_pivot_moves_center_and_preserves_size() {
    let original = frame(0);
    let pivot = Point::new(20., 30.);
    let rotated = original.rotated_about(pivot, 90.);
    assert!(rotated.center.distance(Point::new(-20., 90.)) < 1e-9);
    assert_eq!((rotated.width, rotated.height), (80., 40.));
    assert!(
        rotated
            .rotated_about(pivot, 0.)
            .center
            .distance(original.center)
            < 1e-9
    );
}

#[test]
fn affine_composition_inverse_and_exact_quarter_turns() {
    use hoshi_core::geometry::Affine;
    let p = Point::new(17., -9.);
    let pivot = Point::new(3., 5.);
    assert_eq!(Affine::IDENTITY.apply(p), p);
    assert_eq!(Affine::IDENTITY.coefficients(), [1., 0., 0., 1., 0., 0.]);
    let translate = Affine::translate(7.25, -3.5);
    let rotate = Affine::rotate_about(pivot, 37.);
    let scale = Affine::scale_about(pivot, 2., -3.);
    let shear = Affine::from_coefficients([2., 0.3, 0.7, 3., 8., -4.]);
    for (t, inverse) in [
        (translate, Affine::translate(-7.25, 3.5)),
        (rotate, Affine::rotate_about(pivot, -37.)),
        (scale, Affine::scale_about(pivot, 0.5, -1. / 3.)),
        (shear, shear.inverse().unwrap()),
    ] {
        assert!(t.then(&inverse).apply(p).distance(p) < 1e-9);
        assert!(inverse.apply(t.apply(p)).distance(p) < 1e-9);
    }
    let quarter = Affine::rotate_about(pivot, 90.);
    assert_eq!(
        quarter
            .then(&quarter)
            .then(&quarter)
            .then(&quarter)
            .apply(p),
        p
    );
    assert_ne!(rotate.then(&scale).apply(p), scale.then(&rotate).apply(p));
    for angle in [0., 37., 90., 180., 270.] {
        for horizontal in [false, true] {
            for vertical in [false, true] {
                let frame = Frame {
                    angle_degrees: angle,
                    flip_horizontal: horizontal,
                    flip_vertical: vertical,
                    ..frame(0)
                };
                assert!(
                    Affine::from_frame(frame)
                        .apply(p)
                        .distance(frame.local_to_document(p))
                        < 1e-12
                );
            }
        }
    }
    for invalid in [
        Affine::scale(0., 1.),
        Affine::scale(f64::NAN, 1.),
        Affine::scale(f64::MAX, f64::MAX),
        Affine::from_coefficients([1e-320, 0., 0., 1., 0., 0.]),
    ] {
        assert!(matches!(
            invalid.inverse(),
            Err(hoshi_core::Error::InvalidShape)
        ));
    }
}

#[test]
fn affine_identity_preserves_finite_coordinate_bits() {
    use hoshi_core::geometry::Affine;
    for point in [
        Point::new(-0.0, 0.0),
        Point::new(f64::MIN_POSITIVE, -f64::MIN_POSITIVE),
        Point::new(f64::MAX, -f64::MAX),
    ] {
        let mapped = Affine::IDENTITY.apply(point);
        assert_eq!(mapped.x.to_bits(), point.x.to_bits());
        assert_eq!(mapped.y.to_bits(), point.y.to_bits());
    }
}

// Reference rotation using the unit circle, independent of Frame transforms.
fn document_point(angle: i32, x: f64, y: f64) -> Point {
    let (c, s) = match angle {
        0 => (1., 0.),
        90 => (0., 1.),
        180 => (-1., 0.),
        270 => (0., -1.),
        30 => (3_f64.sqrt() / 2., 0.5),
        _ => unreachable!(),
    };
    Point::new(80. + c * x - s * y, 70. + s * x + c * y)
}

#[test]
fn quarter_turn_axes_are_exact() {
    // Each turn maps (x,y) to (-y,x).
    let (mut x, mut y) = (1., 0.);
    for angle in [0, 90, 180, 270, 360] {
        assert_eq!(frame(angle).axes(), (Point::new(x, y), Point::new(-y, x)));
        (x, y) = (-y, x);
    }
}

#[test]
fn containment_at_each_edge() {
    // Half extents are 40 and 20. Only test exact equality without trig rounding.
    for angle in [0, 30] {
        for sign in [-1., 1.] {
            for d in [-0.01, 0., 0.01] {
                if angle == 30 && d == 0. {
                    continue;
                }
                for (x, y) in [(sign * (40. + d), 7.), (-11., sign * (20. + d))] {
                    assert_eq!(frame(angle).contains(document_point(angle, x, y)), d <= 0.);
                }
            }
        }
    }
}

#[test]
fn resize_dimensions_and_stationary_handles() {
    for angle in [0, 90, 180, 270, 30] {
        for handle in ResizeHandle::ALL {
            let (x, y) = handle.signs();
            let w = if x == 0. { 80. } else { 100. };
            let h = if y == 0. { 40. } else { 30. };
            // Project (100,30) onto (2,1): (2,1)*230/5. Edges scale
            // from their sole moving dimension. Minimum locked size is 2x1.
            let locked = if x == 0. {
                (60., 30.)
            } else if y == 0. {
                (100., 50.)
            } else {
                (92., 46.)
            };
            let minimum = (
                if x == 0. { 80. } else { 1. },
                if y == 0. { 40. } else { 1. },
            );
            for (dx, dy, lock, size) in [
                (100., 30., false, (w, h)),
                (-100., 30., false, (w, h)),
                (100., -30., false, (w, h)),
                (-100., -30., true, locked),
                (100., 30., true, locked),
                (0.2, 0.2, false, minimum),
                (0.2, 0.2, true, (2., 1.)),
            ] {
                check_resize(angle, handle, (dx, dy), lock, size);
            }
        }
    }
}

fn check_resize(
    angle: i32,
    handle: ResizeHandle,
    (dx, dy): (f64, f64),
    preserve_aspect: bool,
    (width, height): (f64, f64),
) {
    let (x, y) = handle.signs();
    let (ax, ay) = (-40. * x, -20. * y);
    let anchor = document_point(angle, ax, ay);
    // After crossing, the stationary point changes handle names on that axis.
    let rx = if dx < 0. { -x } else { x };
    let ry = if dy < 0. { -y } else { y };
    let fixed = ResizeHandle::ALL
        .into_iter()
        .find(|h| h.signs() == (-rx, -ry))
        .unwrap();
    // Center is the midpoint between the anchor and the constrained endpoint.
    let center = document_point(angle, ax + rx * width / 2., ay + ry * height / 2.);
    for mirrored in [false, true] {
        let start = Frame {
            flip_horizontal: mirrored,
            flip_vertical: mirrored,
            ..frame(angle)
        };
        let result = start.resized(
            handle,
            document_point(angle, -ax, -ay).translated(3., -5.),
            document_point(angle, ax + x * dx, ay + y * dy).translated(3., -5.),
            ResizeConstraints {
                preserve_aspect,
                from_center: false,
            },
        );
        assert_eq!(
            (result.width, result.height, result.angle_degrees),
            (width, height, f64::from(angle))
        );
        assert_eq!(
            result.flip_horizontal,
            if rx == x { mirrored } else { !mirrored }
        );
        assert_eq!(
            result.flip_vertical,
            if ry == y { mirrored } else { !mirrored }
        );
        assert!(result.center.distance(center) < 1e-10);
        assert!(result.handle(fixed).distance(anchor) < 1e-10);
    }
}

fn blank_shape() -> Shape {
    Shape::new(
        ShapeKind::Rectangle,
        0,
        0,
        1,
        1,
        ShapeStyle::Fill(Color::rgba(0, 0, 0, 255)),
    )
}

#[test]
fn pivot_rotation_and_shape_round_trip() {
    // From 30 to 90 degrees, rotate the radius (60,40) by 60 degrees.
    let rotated = frame(30).rotated_about(Point::new(20., 30.), 90.);
    let root = 3_f64.sqrt();
    assert!(
        rotated
            .center
            .distance(Point::new(50. - 20. * root, 50. + 30. * root))
            < 1e-10
    );
    assert_eq!(rotated.angle_degrees, 90.);
    // Odd dimensions with half-integral centers have integral shape origins.
    for angle in [30, 90, 180, 270] {
        let f = Frame {
            center: Point::new(-12.5, 65.5),
            width: 31.,
            height: 17.,
            flip_horizontal: angle == 30,
            flip_vertical: angle == 90,
            ..frame(angle)
        };
        assert_eq!(Frame::from_shape(f.apply_to(blank_shape())), f);
    }
}

#[test]
fn rotated_preview_clips_to_canvas_and_selection() {
    use hoshi_core::{Document, SelectionArea, SelectionMode};
    // Half extents (20√3+10,20+10√3) around (80,70), rounded
    // outward with one pixel of padding, give [34,126) x [31,109).
    let shape = frame(30).apply_to(blank_shape());
    for (w, h, expected) in [
        (140, 120, Some((34, 31, 92, 78))),
        (100, 90, Some((34, 31, 66, 59))),
        (35, 120, None),
        (140, 32, None),
    ] {
        let mut doc = Document::new(w, h).unwrap();
        doc.begin_shape(shape).unwrap();
        assert_eq!(doc.live_edit_bounds(), expected);
    }
    // A selection ending exactly at either padded edge has zero overlap.
    for (width, height, expected) in [
        (34., 60., None),
        (60., 31., None),
        (60., 60., Some((34, 31, 26, 29))),
    ] {
        let mut doc = Document::new(140, 120).unwrap();
        doc.select(
            SelectionArea::Rectangle {
                x: 0.,
                y: 0.,
                width,
                height,
            },
            SelectionMode::Replace,
        )
        .unwrap();
        doc.begin_shape(shape).unwrap();
        assert_eq!(doc.live_edit_bounds(), expected);
    }
}
