//! Recognize ICC profiles that can be assigned sRGB without converting pixels.
use std::collections::BTreeMap;

const SRGB: [[f64; 3]; 3] = [
    [0.4361, 0.2225, 0.0139],
    [0.3851, 0.7169, 0.0971],
    [0.1431, 0.0606, 0.7141],
];
const D50: [f64; 3] = [0.9642, 1.0, 0.8249];
// v2 profiles such as the common HP/Photoshop `sRGB IEC61966-2.1` store the D65 media white in `wtpt`; their colorants are still D50-adapted.
const D65: [f64; 3] = [0.9505, 1.0, 1.0891];

/// Accepts only bounded RGB or gray profiles with sRGB-equivalent tone curves.
pub(crate) fn is_srgb_equivalent(profile: &[u8]) -> bool {
    check_profile(profile) == Some(true)
}

fn word(data: &[u8], offset: usize) -> Option<usize> {
    Some(u32::from_be_bytes(*data.get(offset..)?.first_chunk()?) as usize)
}

fn fixed(data: &[u8], offset: usize) -> Option<f64> {
    let raw = i32::from_be_bytes(*data.get(offset..)?.first_chunk()?);
    Some(f64::from(raw) / 65536.0)
}

fn check_profile(data: &[u8]) -> Option<bool> {
    let size = word(data, 0)?;
    if size > 1024 * 1024 {
        return None;
    }
    let data = data.get(..size)?;
    let version = *data.get(8)?;
    if !matches!(version, 2 | 4) || data.get(36..40)? != b"acsp" || data.get(20..24)? != b"XYZ " {
        return None;
    }
    let count = word(data, 128)?;
    if count > 100 {
        return None;
    }
    let table_end = 132 + count * 12;
    let mut tags = BTreeMap::new();
    for entry in data.get(132..table_end)?.as_chunks::<12>().0 {
        let name = entry.first_chunk::<4>()?;
        let start = word(entry, 4)?;
        let len = word(entry, 8)?;
        let payload = data.get(start..)?.get(..len)?;
        if start < table_end || tags.insert(name, payload).is_some() {
            return None;
        }
    }

    match data.get(16..20)? {
        b"GRAY" => return Some(matches_curve(tags.get(b"kTRC")?)),
        b"RGB " => (),
        _ => return None,
    }
    // These transforms take precedence over the RGB matrix and tone curves.
    if tags
        .keys()
        .any(|name| matches!(*name, b"A2B0" | b"A2B1" | b"A2B2") || name.starts_with(b"B2A"))
    {
        return None;
    }
    match tags.get(b"wtpt") {
        Some(tag) if matches_xyz(tag, D50) => (),
        Some(tag) if version == 2 && matches_xyz(tag, D65) => (),
        None if version == 4 => (),
        _ => return None,
    }
    for (name, expected) in [b"rXYZ", b"gXYZ", b"bXYZ"].into_iter().zip(SRGB) {
        if !matches_xyz(tags.get(name)?, expected) {
            return None;
        }
    }
    Some(
        [b"rTRC", b"gTRC", b"bTRC"]
            .iter()
            .all(|name| tags.get(name).is_some_and(|tag| matches_curve(tag))),
    )
}

fn matches_xyz(tag: &[u8], expected: [f64; 3]) -> bool {
    tag.starts_with(b"XYZ ")
        && expected.into_iter().enumerate().all(|(i, value)| {
            fixed(tag, 8 + 4 * i).is_some_and(|actual| (actual - value).abs() <= 0.003)
        })
}

fn linear_srgb(x: f64) -> f64 {
    if x <= 0.04045 {
        x / 12.92
    } else {
        ((x + 0.055) / 1.055).powf(2.4)
    }
}

fn matches_curve(tag: &[u8]) -> bool {
    let mut previous = f64::NEG_INFINITY;
    for i in 0..=u8::MAX {
        let x = f64::from(i) / 255.0;
        let Some(y) = sample(tag, i) else {
            return false;
        };
        if !y.is_finite() || y < previous || (y - linear_srgb(x)).abs() > 2.5 / 255.0 {
            return false;
        }
        previous = y;
    }
    true
}

fn sample(tag: &[u8], step: u8) -> Option<f64> {
    let x = f64::from(step) / 255.0;
    let body = tag.get(12..)?;
    match tag.get(..4)? {
        b"curv" => {
            let count = word(tag, 8)?;
            let (values, _) = body.as_chunks::<2>();
            let values = values.get(..count)?;
            let read = |i| Some(f64::from(u16::from_be_bytes(*values.get(i)?)));
            match count {
                0 => None,
                1 => Some(x.powf(read(0)? / 256.0)),
                _ => {
                    // Keep the position in units of 1/255 until interpolation.
                    let pos = usize::from(step) * (count - 1);
                    let index = pos / 255;
                    let fraction = f64::from(u8::try_from(pos % 255).ok()?) / 255.0;
                    let low = read(index)?;
                    let high = read((index + 1).min(count - 1))?;
                    Some((low + (high - low) * fraction) / 65535.0)
                }
            }
        }
        b"para" => parametric(u16::from_be_bytes(*tag.get(8..)?.first_chunk()?), body, x),
        _ => None,
    }
}

// ICC parametricCurveType functions 0–4, in parameter order g, a, b, c, d, e, f.
fn parametric(kind: u16, body: &[u8], x: f64) -> Option<f64> {
    let g = fixed(body, 0)?;
    if kind == 0 {
        return Some(x.powf(g));
    }
    let a = fixed(body, 4)?;
    let b = fixed(body, 8)?;
    let power = || (a * x + b).powf(g);
    match kind {
        1 | 2 if a != 0.0 => {
            let c = if kind == 2 { fixed(body, 12)? } else { 0.0 };
            Some(if x >= -b / a { power() + c } else { c })
        }
        3 | 4 => {
            let c = fixed(body, 12)?;
            let d = fixed(body, 16)?;
            let (e, f) = if kind == 4 {
                (fixed(body, 20)?, fixed(body, 24)?)
            } else {
                (0.0, 0.0)
            };
            Some(if x >= d { power() + e } else { c * x + f })
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn append_fixed(data: &mut Vec<u8>, values: &[f64]) {
        for value in values {
            data.extend(((value * 65536.0).round() as i32).to_be_bytes());
        }
    }

    fn para(kind: u16, values: &[f64]) -> Vec<u8> {
        let mut tag = b"para\0\0\0\0".to_vec();
        tag.extend(kind.to_be_bytes());
        tag.extend([0; 2]);
        append_fixed(&mut tag, values);
        tag
    }

    fn srgb_curve() -> Vec<u8> {
        para(3, &[2.4, 1.0 / 1.055, 0.055 / 1.055, 1.0 / 12.92, 0.04045])
    }

    fn gamma(value: f64) -> Vec<u8> {
        let mut tag = b"curv\0\0\0\0\0\0\0\x01".to_vec();
        tag.extend(((value * 256.0).round() as u16).to_be_bytes());
        tag
    }

    fn profile(space: &[u8; 4], tags: &[(&[u8; 4], &[u8])]) -> Vec<u8> {
        let mut data = vec![0; 132 + 12 * tags.len()];
        data[8] = 4;
        data[16..20].copy_from_slice(space);
        data[20..24].copy_from_slice(b"XYZ ");
        data[36..40].copy_from_slice(b"acsp");
        data[128..132].copy_from_slice(&(tags.len() as u32).to_be_bytes());
        for (i, (name, tag)) in tags.iter().enumerate() {
            let offset = data.len() as u32;
            let start = 132 + i * 12;
            data[start..start + 4].copy_from_slice(*name);
            data[start + 4..start + 8].copy_from_slice(&offset.to_be_bytes());
            data[start + 8..start + 12].copy_from_slice(&(tag.len() as u32).to_be_bytes());
            data.extend_from_slice(tag);
            data.resize(data.len().next_multiple_of(4), 0);
        }
        let size = data.len() as u32;
        data[..4].copy_from_slice(&size.to_be_bytes());
        data
    }

    fn rgb(primaries: [[f64; 3]; 3], curve: &[u8], white: Option<[f64; 3]>) -> Vec<u8> {
        let xyz = |values: [f64; 3]| {
            let mut tag = b"XYZ \0\0\0\0".to_vec();
            append_fixed(&mut tag, &values);
            tag
        };
        let [r, g, b] = primaries.map(xyz);
        let mut tags: Vec<(&[u8; 4], &[u8])> = vec![
            (b"rXYZ", &r),
            (b"gXYZ", &g),
            (b"bXYZ", &b),
            (b"rTRC", curve),
            (b"gTRC", curve),
            (b"bTRC", curve),
        ];
        let point = white.map(xyz);
        if let Some(tag) = &point {
            tags.push((b"wtpt", tag));
        }
        profile(b"RGB ", &tags)
    }

    fn srgb_table(count: u32) -> Vec<u8> {
        let mut table = b"curv\0\0\0\0".to_vec();
        table.extend(count.to_be_bytes());
        for i in 0..count {
            let y = linear_srgb(f64::from(i) / f64::from(count - 1));
            table.extend(((y * 65535.0).round() as u16).to_be_bytes());
        }
        table
    }

    #[test]
    fn rejects_transforms_overriding_srgb_matrix_and_curves() {
        for name in [b"A2B0", b"A2B1", b"A2B2", b"B2A0", b"B2A1", b"B2A2"] {
            let mut data = rgb(SRGB, &srgb_curve(), Some(D50));
            // Repurpose the optional v4 white point tag, preserving all six RGB tags.
            let offset = data.windows(4).position(|bytes| bytes == b"wtpt").unwrap();
            data[offset..offset + 4].copy_from_slice(name);
            assert!(!is_srgb_equivalent(&data));
        }
    }

    #[test]
    fn rejects_single_level_spike_and_in_tolerance_decrease() {
        let mut table = srgb_table(256);
        assert!(is_srgb_equivalent(&rgb(SRGB, &table, None)));
        let offset = 12 + 2 * 132;
        table[offset..offset + 2].copy_from_slice(&u16::MAX.to_be_bytes());
        assert!(!is_srgb_equivalent(&rgb(SRGB, &table, None)));

        // Swapping adjacent levels stays within tolerance but reverses the slope.
        let mut table = srgb_table(256);
        table[offset..offset + 4].rotate_left(2);
        assert!(!is_srgb_equivalent(&rgb(SRGB, &table, None)));
    }

    #[test]
    fn accepts_srgb_and_close_gamma_curves() {
        for curve in [
            srgb_curve(),
            srgb_table(1024),
            gamma(2.2),
            para(0, &[2.2]),
            para(1, &[2.2, 1., 0.]),
            para(2, &[2.2, 1., 0., 0.]),
            para(
                4,
                &[2.4, 1. / 1.055, 0.055 / 1.055, 1. / 12.92, 0.04045, 0., 0.],
            ),
        ] {
            assert!(is_srgb_equivalent(&rgb(SRGB, &curve, Some(D50))));
        }
        assert!(is_srgb_equivalent(&profile(
            b"GRAY",
            &[(b"kTRC", &srgb_curve())]
        )));
    }

    #[test]
    fn checks_white_point_by_version() {
        for (white, v4, v2) in [
            (None, true, false),
            (Some(D50), true, true),
            (Some(D65), false, true),
            (Some([0.9, 1., 0.9]), false, false),
        ] {
            let mut data = rgb(SRGB, &srgb_curve(), white);
            assert_eq!(is_srgb_equivalent(&data), v4);
            data[8] = 2;
            assert_eq!(is_srgb_equivalent(&data), v2);
        }
    }

    #[test]
    fn rejects_wide_gamut_and_incompatible_curves() {
        let p3 = [
            [0.5151, 0.2412, -0.0011],
            [0.2919, 0.6922, 0.0419],
            [0.1572, 0.0666, 0.7841],
        ];
        let adobe = [
            [0.6098, 0.3111, 0.0195],
            [0.2052, 0.6257, 0.0609],
            [0.1492, 0.0632, 0.7446],
        ];
        for primaries in [p3, adobe] {
            assert!(!is_srgb_equivalent(&rgb(
                primaries,
                &srgb_curve(),
                Some(D50)
            )));
        }
        for curve in [
            gamma(1.8),
            para(5, &[2.2, 1., 0.]),
            para(3, &[2.2]),
            b"curv\0\0\0\0\xff\xff\xff\xff".to_vec(),
        ] {
            assert!(!is_srgb_equivalent(&rgb(SRGB, &curve, None)));
        }
    }

    #[test]
    fn rejects_malformed_headers_and_tag_ranges() {
        let valid = rgb(SRGB, &srgb_curve(), Some(D50));
        for (offset, value) in [
            (0, valid.len() as u32 + 1),
            (0, 143),
            (8, 3 << 24),
            (16, u32::from_be_bytes(*b"CMYK")),
            (20, 0),
            (36, 0),
            (128, 101),
            (136, valid.len() as u32),
            (140, u32::MAX),
        ] {
            let mut data = valid.clone();
            data[offset..offset + 4].copy_from_slice(&value.to_be_bytes());
            assert!(!is_srgb_equivalent(&data), "offset {offset}");
        }
        let mut large = valid;
        large.resize(2 << 20, 0);
        large[..4].copy_from_slice(&(2u32 << 20).to_be_bytes());
        assert!(!is_srgb_equivalent(&large));
    }

    #[test]
    fn every_truncation_is_safe_even_with_adjusted_size() {
        let valid = rgb(SRGB, &srgb_curve(), Some(D50));
        for end in 0..valid.len() {
            assert!(!is_srgb_equivalent(&valid[..end]));
            if end >= 4 {
                let mut truncated = valid[..end].to_vec();
                truncated[..4].copy_from_slice(&(end as u32).to_be_bytes());
                assert!(!is_srgb_equivalent(&truncated));
            }
        }
    }
}
