//! Separable resampling in premultiplied RGBA, with optional sRGB linearization.
mod filter;
mod kernel;
mod regions;

use crate::convert::{dimension_f64, pixel_index, size_u64};
use crate::{Color, Error, MemoryReservation, PixelStore, Resampling, ResizeOptions};
use filter::{Filter, ROW_CACHE_BYTES, ROW_CACHE_ENTRIES, Row};
pub(crate) use kernel::cubic;
use kernel::{Axis, decode};
use regions::{collect_regions, merge_spans, output_footprint, row_events};

fn source_padding(source: u32, target: u32, method: Resampling) -> f64 {
    if source == target || method == Resampling::Nearest {
        return 0.;
    }
    let ratio = dimension_f64(source) / dimension_f64(target);
    match method {
        Resampling::BilinearLowQuality => 1.,
        Resampling::Bilinear => ratio.max(1.),
        Resampling::Bicubic | Resampling::BicubicSmooth => 2. * ratio.max(1.),
        Resampling::Fant if ratio > 1. => 0.,
        Resampling::Fant => 1.,
        Resampling::AdaptiveSharp if ratio <= 1. => 2.,
        _ => 3. * ratio.max(1.),
    }
}

/// Scanline filtering keeps the floating-point working set independent of image
/// area. Only destination regions touched by allocated source tiles are visited.
/// Uniform layers, including maximum-size empty canvases, resize without buffers.
pub(crate) fn resize(
    input: &PixelStore,
    source: (u32, u32),
    target: (u32, u32),
    options: ResizeOptions,
) -> Result<PixelStore, Error> {
    if source == target {
        return Ok(input.clone());
    }

    let (mut output, uniform) = initial_output(input, source, target, options);
    if uniform {
        return Ok(output);
    }
    let order = pass_order(source, target, options);
    let mut regions = collect_regions(input, &order, options)?;
    if regions.rectangles.is_empty() {
        return Ok(output);
    }
    let (output_bytes, max_row) = output_footprint(&regions.rectangles, order.target)?;
    // Fail an obviously over-budget enlargement before building filter tables or
    // entering its pixel loops. Real tiles still reserve their memory as written.
    drop(MemoryReservation::new(output_bytes)?);

    for spans in regions.source_rows.values_mut() {
        merge_spans(spans);
    }
    let events = row_events(&regions.rectangles)?;
    let (sw, sh) = order.source;
    let (dw, dh) = order.target;
    let axes = Axis::new(pixel_index(sw)?, pixel_index(dw)?, options.method)?.zip(Axis::new(
        pixel_index(sh)?,
        pixel_index(dh)?,
        options.method,
    )?);
    preflight(output_bytes, max_row, dw, axes.is_none())?;
    let mut decoded = [0.; 256];
    for (entry, value) in decoded.iter_mut().zip(0..=u8::MAX) {
        *entry = decode(value, options.gamma_correction);
    }

    let filter = Filter {
        input,
        order,
        options,
        axes,
        decoded,
        source_rows: &regions.source_rows,
    };
    filter.scan(&regions.rectangles, &events, &mut output)?;
    Ok(output)
}

fn initial_output(
    input: &PixelStore,
    source: (u32, u32),
    target: (u32, u32),
    options: ResizeOptions,
) -> (PixelStore, bool) {
    // A tiny edited canvas can be logically uniform even if it retains one
    // allocated tile. Recognize that before a very large enlargement.
    if u64::from(source.0) * u64::from(source.1) <= u64::from(crate::TILE_SIZE).pow(2) {
        let color = input.get(0, 0);
        if input.iter().all(|&p| p == color) {
            let color = if options.method == Resampling::Nearest || color.a != 0 {
                color
            } else {
                Color::TRANSPARENT
            };
            return (PixelStore::new(target.0, target.1, color), true);
        }
    }
    let background = if options.method == Resampling::Nearest || input.background().a != 0 {
        input.background()
    } else {
        Color::TRANSPARENT
    };

    let output = PixelStore::new(target.0, target.1, background);
    (output, input.is_uniform())
}

struct PassOrder {
    source: (u32, u32),
    target: (u32, u32),
    transposed: bool,
}

fn pass_order(source: (u32, u32), target: (u32, u32), options: ResizeOptions) -> PassOrder {
    // Keep the reference implementation's pass ordering, including its rounding
    // behavior, but transpose access instead of building the other full frame.
    let transposed = options.method != Resampling::Nearest
        && u64::from(target.0) * u64::from(source.1) > u64::from(source.0) * u64::from(target.1);
    let (source, target) = if transposed {
        ((source.1, source.0), (target.1, target.0))
    } else {
        (source, target)
    };

    PassOrder {
        source,
        target,
        transposed,
    }
}

fn preflight(output_bytes: u64, max_row: u32, dw: u32, nearest: bool) -> Result<(), Error> {
    let cache_metadata = size_u64(ROW_CACHE_ENTRIES * std::mem::size_of::<Row>())?;
    let scratch_bytes = if nearest {
        cache_metadata
    } else {
        let row_bytes = u64::from(max_row.min(dw)) * 32;
        row_bytes
            + (size_u64(ROW_CACHE_BYTES)?).min(row_bytes * size_u64(ROW_CACHE_ENTRIES)?)
            + cache_metadata
    };
    // Axis tables are now live, so this includes their cost together with all
    // documents/history. No transient preflight reservation is double charged.
    drop(MemoryReservation::new(
        output_bytes
            .checked_add(scratch_bytes)
            .ok_or(Error::MemoryLimit)?,
    )?);

    Ok(())
}

#[cfg(test)]
mod tests;

#[cfg(test)]
#[test]
fn each_method_preserves_reference_downsample_bytes() {
    let red = Color::rgba(255, 0, 0, 255);
    let input = PixelStore::from_vec(2, 1, vec![red, Color::TRANSPARENT]).unwrap();
    for method in [
        Resampling::Nearest,
        Resampling::Bicubic,
        Resampling::BicubicSmooth,
        Resampling::Bilinear,
        Resampling::BilinearLowQuality,
        Resampling::AdaptiveSharp,
        Resampling::Lanczos,
        Resampling::Fant,
    ] {
        let pixels = resize(&input, (2, 1), (1, 1), method.into()).unwrap();
        let expected = if method == Resampling::Nearest {
            Color::TRANSPARENT
        } else {
            Color::rgba(255, 0, 0, 128)
        };
        assert_eq!(pixels.get(0, 0), expected, "{method:?}");
    }
}
