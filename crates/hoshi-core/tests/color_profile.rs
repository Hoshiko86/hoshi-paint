use hoshi_core::{Color, ColorProfile, DisplayTransform, Document, ProfileError, ProjectError};
use moxcms::{
    ColorProfile as Icc, DataColorSpace, LutMultidimensionalType, LutWarehouse, ProfileClass,
    ToneReprCurve,
};

fn parse(profile: Icc) -> ColorProfile {
    ColorProfile::from_icc(&profile.encode().unwrap()).unwrap()
}

#[test]
fn display_transform_clips_red_and_preserves_neutrals_and_alpha() {
    fn shareable<T: Send + Sync>() {}
    shareable::<DisplayTransform>();
    let transform = parse(Icc::new_display_p3()).to_srgb_transform().unwrap();
    let mut pixels = [255, 0, 0, 37, 128, 128, 128, 0];
    transform.apply_rgba8(&mut pixels);
    assert!(
        pixels[0] >= 254 && pixels[1] <= 1 && pixels[2] <= 1,
        "{pixels:?}"
    );
    assert!(
        pixels[4..7].iter().all(|c| c.abs_diff(128) <= 1),
        "{pixels:?}"
    );
    assert_eq!((pixels[3], pixels[7]), (37, 0));
}

#[test]
fn srgb_transform_preserves_all_channel_levels() {
    let transform = parse(Icc::new_srgb()).to_srgb_transform().unwrap();
    let original: Vec<_> = (0..=255u8).flat_map(|i| [i, 255 - i, i / 2, i]).collect();
    let mut pixels = original.clone();
    transform.apply_rgba8(&mut pixels);
    assert!(pixels.iter().zip(original).all(|(a, b)| a.abs_diff(b) <= 1));
}

#[test]
fn srgb_requires_matching_colorants_and_all_three_curves() {
    assert!(parse(Icc::new_srgb()).is_srgb());
    assert!(!parse(Icc::new_display_p3()).is_srgb());
    assert!(!parse(Icc::new_adobe_rgb()).is_srgb());
    let mut input = Icc::new_srgb();
    input.profile_class = ProfileClass::InputDevice;
    input.blue_trc = Icc::new_adobe_rgb().blue_trc;
    assert!(!parse(input).is_srgb());
}

#[test]
fn distinguishable_near_black_values_keep_the_profile() {
    let mut input = Icc::new_srgb();
    // At input 10 this changes linear light by less than 0.001 but nearly
    // two encoded levels. The rest of the curve above the toe is unchanged.
    let Some(ToneReprCurve::Parametric(params)) = &mut input.red_trc else {
        panic!("expected parametric sRGB curve");
    };
    params[3] = 1. / 16.;
    let profile = parse(input);
    assert!(!profile.is_srgb());
    assert!(
        Document::default()
            .with_profile(Some(profile))
            .profile()
            .is_some()
    );
}

#[test]
fn transform_tables_override_matching_srgb_curves() {
    let lut = LutWarehouse::Multidimensional(LutMultidimensionalType {
        num_input_channels: 3,
        num_output_channels: 3,
        grid_points: [0; 16],
        clut: None,
        a_curves: vec![],
        b_curves: vec![ToneReprCurve::Lut(vec![]); 3],
        m_curves: vec![],
        matrix: Default::default(),
        bias: Default::default(),
    });
    let mut forward = Icc::new_srgb();
    forward.lut_a_to_b_perceptual = Some(lut.clone());
    assert!(!parse(forward).is_srgb());
    let mut reverse = Icc::new_srgb();
    reverse.lut_b_to_a_colorimetric = Some(lut);
    assert!(!parse(reverse).is_srgb());
}

#[test]
fn unsupported_profiles_are_distinct_from_malformed_data() {
    let mut cmyk = Icc::new_srgb();
    cmyk.color_space = DataColorSpace::Cmyk;
    // The RGB source’s CICP tag is invalid for CMYK and for output devices.
    cmyk.cicp = None;
    let mut output = Icc::new_srgb();
    output.profile_class = ProfileClass::OutputDevice;
    output.cicp = None;
    for profile in [Icc::new_gray_with_gamma(2.2), cmyk, output] {
        assert_eq!(
            ColorProfile::from_icc(&profile.encode().unwrap()),
            Err(ProfileError::Unsupported)
        );
    }
    let mut bytes = Icc::new_display_p3().encode().unwrap();
    let last = bytes.pop().unwrap();
    assert_eq!(ColorProfile::from_icc(&bytes), Err(ProfileError::Invalid));
    bytes.push(last);
    bytes.resize(1024 * 1024, 0);
    bytes[..4].copy_from_slice(&1_048_576u32.to_be_bytes());
    assert_eq!(ColorProfile::from_icc(&bytes).unwrap().icc_bytes(), bytes);
    bytes.push(0);
    let size = u32::try_from(bytes.len()).unwrap();
    bytes[..4].copy_from_slice(&size.to_be_bytes());
    assert_eq!(ColorProfile::from_icc(&bytes), Err(ProfileError::Invalid));
}

#[test]
fn project_keeps_exact_profile_and_unconverted_pixels() {
    let bytes = Icc::new_display_p3().encode().unwrap();
    let color = Color::rgba(155, 68, 91, 234);
    let doc = Document::from_rgba(1, 1, 96., vec![color]).unwrap();
    let before = doc.snapshot();
    let doc = doc.with_profile(Some(ColorProfile::from_icc(&bytes).unwrap()));
    assert!(!before.same_storage_as(&doc));
    assert_ne!(before, doc.snapshot());
    let encoded = doc.encode_project().unwrap();
    assert_eq!(&encoded[39..43], b"ICCP");
    let loaded = Document::decode_project(&encoded).unwrap();
    assert_eq!(loaded.profile().unwrap().icc_bytes(), bytes);
    assert_eq!(loaded.layers()[0].pixels().get(0, 0), color);
    assert_eq!(loaded.snapshot(), doc.snapshot());
}

#[test]
fn srgb_has_no_document_chunks() {
    for profile in [None, Some(parse(Icc::new_srgb()))] {
        let doc = Document::default().with_profile(profile);
        let encoded = doc.encode_project().unwrap();
        assert_eq!(&encoded[35..39], &[0; 4]);
        assert!(
            Document::decode_project(&encoded)
                .unwrap()
                .profile()
                .is_none()
        );
    }
}

#[test]
fn duplicate_corrupt_and_oversized_profile_chunks_are_invalid() {
    let doc = Document::default().with_profile(Some(parse(Icc::new_display_p3())));
    let encoded = doc.encode_project().unwrap();
    let mut duplicate = encoded.clone();
    duplicate[35..39].copy_from_slice(&2u32.to_le_bytes());
    let end = 47 + doc.profile().unwrap().icc_bytes().len();
    duplicate.splice(end..end, encoded[39..end].iter().copied());
    let mut corrupt = encoded.clone();
    corrupt[47 + 36..47 + 40].fill(0); // ICC signature
    let mut oversized = encoded;
    oversized[43..47].copy_from_slice(&1_048_577u32.to_le_bytes());
    for mut data in [duplicate, corrupt, oversized] {
        let end = data.len() - 4;
        let crc = crc32fast::hash(&data[..end]);
        data[end..].copy_from_slice(&crc.to_le_bytes());
        assert!(matches!(
            Document::decode_project(&data),
            Err(ProjectError::InvalidData)
        ));
    }
}

#[test]
fn profile_assignment_leaves_undo_and_redo_history_unchanged() {
    let mut doc = Document::new(1, 1).unwrap();
    let original = doc.snapshot();
    assert!(doc.fill_selection(Color::rgba(1, 2, 3, 255)).unwrap());
    let painted = doc.snapshot();
    doc = doc.with_profile(Some(parse(Icc::new_display_p3())));
    assert_eq!(doc.snapshot(), painted);
    assert!(doc.undo().unwrap());
    doc = doc.with_profile(Some(parse(Icc::new_display_p3())));
    assert_eq!(doc.snapshot(), original);
    assert!(doc.redo().unwrap());
    assert_eq!(doc.snapshot(), painted);
}

#[test]
fn disk_history_restores_profile_on_undo_and_redo() {
    let scratch = tempfile::tempdir().unwrap();
    let expected = parse(Icc::new_display_p3());
    let mut doc = Document::new(2, 2)
        .unwrap()
        .with_profile(Some(parse(Icc::new_display_p3())));
    doc.set_history_directory(scratch.path()).unwrap();
    assert_eq!(doc.undo_len(), 0);
    let paint = Color::rgba(87, 105, 210, 255);
    assert!(doc.fill_selection(paint).unwrap());
    assert_eq!(doc.profile(), Some(&expected));
    assert_eq!(doc.undo_len(), 1);
    assert!(doc.history_storage_bytes() > 0);
    assert!(doc.undo().unwrap());
    assert_eq!(doc.profile(), Some(&expected));
    assert_eq!(doc.layers()[0].pixels().get(0, 0), Color::TRANSPARENT);
    assert!(doc.redo().unwrap());
    assert_eq!(doc.profile(), Some(&expected));
    assert_eq!(doc.layers()[0].pixels().get(0, 0), paint);
}
