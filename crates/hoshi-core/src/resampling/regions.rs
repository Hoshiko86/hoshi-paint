use super::{PassOrder, source_padding};
use crate::convert::{dimension_f64, saturating_u32, size_u64};
use crate::{Color, Error, MemoryReservation, PixelStore, Resampling, ResizeOptions};
use std::collections::{HashMap, HashSet};

fn affected_axis(left: u32, right: u32, source: u32, target: u32, padding: f64) -> (u32, u32) {
    let scale = dimension_f64(target) / dimension_f64(source);
    let start = ((dimension_f64(left) - padding) * scale).floor() - 2.;
    let end = ((dimension_f64(right) + padding) * scale).ceil() + 2.;
    (
        saturating_u32(start.clamp(0., dimension_f64(target))),
        saturating_u32(end.clamp(0., dimension_f64(target))),
    )
}

/// Estimate the union of affected destination tiles without allocating those
/// pixels. Partial edge tiles use only their valid width/height, and overlapping
/// filter footprints count once. The estimate is deliberately
/// conservative when filtering later cancels pixels back to the background.
pub(super) fn output_footprint(
    rectangles: &[(u32, u32, u32, u32)],
    target: (u32, u32),
) -> Result<(u64, u32), Error> {
    let mut events = Vec::new();
    events
        .try_reserve_exact(rectangles.len() * 2)
        .map_err(|_| Error::MemoryLimit)?;
    for (id, &(_, top, _, bottom)) in rectangles.iter().enumerate() {
        events.push((top / crate::TILE_SIZE, true, id));
        events.push((bottom.div_ceil(crate::TILE_SIZE), false, id));
    }
    events.sort_unstable();
    let mut active = HashSet::new();
    active
        .try_reserve(rectangles.len())
        .map_err(|_| Error::MemoryLimit)?;
    let mut spans = Vec::new();
    spans
        .try_reserve_exact(rectangles.len())
        .map_err(|_| Error::MemoryLimit)?;
    let (mut position, mut pixels, mut max_row) = (0, 0u64, 0u32);
    let span = |start: u32, end: u32, limit: u32| {
        (end * crate::TILE_SIZE).min(limit) - (start * crate::TILE_SIZE).min(limit)
    };
    while position < events.len() {
        let top = events[position].0;
        while position < events.len() && events[position].0 == top {
            let (_, add, id) = events[position];
            if add {
                active.insert(id);
            } else {
                active.remove(&id);
            }
            position += 1;
        }
        let bottom = events.get(position).map_or(top, |e| e.0);
        if top == bottom || active.is_empty() {
            continue;
        }
        spans.clear();
        spans.extend(active.iter().map(|&id| {
            (
                rectangles[id].0 / crate::TILE_SIZE,
                rectangles[id].2.div_ceil(crate::TILE_SIZE),
            )
        }));
        spans.sort_unstable();
        let mut start = spans[0].0;
        let mut end = spans[0].1;
        let mut row_pixels = 0u64;
        for &(left, right) in &spans[1..] {
            if left <= end {
                end = end.max(right);
            } else {
                let width = span(start, end, target.0);
                row_pixels += u64::from(width);
                max_row = max_row.max(width);
                (start, end) = (left, right);
            }
        }
        let width = span(start, end, target.0);
        row_pixels += u64::from(width);
        max_row = max_row.max(width);
        pixels = pixels
            .checked_add(row_pixels * u64::from(span(top, bottom, target.1)))
            .ok_or(Error::MemoryLimit)?;
    }
    let bytes = pixels
        .checked_mul(size_u64(std::mem::size_of::<Color>())?)
        .ok_or(Error::MemoryLimit)?;
    Ok((bytes, max_row))
}

pub(super) type Rect = (u32, u32, u32, u32);
pub(super) type SourceRows = HashMap<u32, Vec<(u32, u32)>>;
pub(super) struct Regions {
    pub(super) rectangles: Vec<Rect>,
    pub(super) source_rows: SourceRows,
    _regions_memory: MemoryReservation,
}

fn changed_bounds(
    input: &PixelStore,
    (left, top, right, bottom): Rect,
    options: ResizeOptions,
) -> Option<Rect> {
    // Tighten a partial tile to its changed pixels. Scaling a single pixel
    // by 512x must not visit the whole 128x128 source tile's 65536² footprint.
    let (mut x0, mut y0, mut x1, mut y1) = (right, bottom, left, top);
    for y in top..bottom {
        for x in left..right {
            let color = input.get(x, y);
            if color != input.background()
                && (options.method == Resampling::Nearest
                    || color.a != 0
                    || input.background().a != 0)
            {
                x0 = x0.min(x);
                y0 = y0.min(y);
                x1 = x1.max(x + 1);
                y1 = y1.max(y + 1);
            }
        }
    }

    (x0 < x1 && y0 < y1).then_some((x0, y0, x1, y1))
}

pub(super) fn collect_regions(
    input: &PixelStore,
    order: &PassOrder,
    options: ResizeOptions,
) -> Result<Regions, Error> {
    let (sw, sh) = order.source;
    let (dw, dh) = order.target;
    let padding_x = source_padding(sw, dw, options.method);
    let padding_y = source_padding(sh, dh, options.method);
    let region_count = input.allocated_rects().count();
    let _regions_memory = MemoryReservation::new(size_u64(region_count)? * 256)?;
    let mut source_rows: HashMap<u32, Vec<(u32, u32)>> = HashMap::new();
    source_rows
        .try_reserve(region_count)
        .map_err(|_| Error::MemoryLimit)?;
    let mut rectangles = Vec::new();
    rectangles
        .try_reserve_exact(region_count)
        .map_err(|_| Error::MemoryLimit)?;

    for rect in input.allocated_rects() {
        let Some((left, top, right, bottom)) = changed_bounds(input, rect, options) else {
            continue;
        };
        let (left, top, right, bottom) = if order.transposed {
            (top, left, bottom, right)
        } else {
            (left, top, right, bottom)
        };
        let spans = source_rows.entry(top / crate::TILE_SIZE).or_default();
        spans.try_reserve(1).map_err(|_| Error::MemoryLimit)?;
        spans.push((left, right));
        let (x0, x1) = affected_axis(left, right, sw, dw, padding_x);
        let (y0, y1) = affected_axis(top, bottom, sh, dh, padding_y);
        if x0 < x1 && y0 < y1 {
            rectangles.push((x0, y0, x1, y1));
        }
    }

    Ok(Regions {
        rectangles,
        source_rows,
        _regions_memory,
    })
}

pub(super) fn merge_spans(spans: &mut Vec<(u32, u32)>) {
    spans.sort_unstable();
    let mut merged = 0;
    for i in 0..spans.len() {
        let (start, end) = spans[i];
        if merged > 0 && start <= spans[merged - 1].1 {
            spans[merged - 1].1 = spans[merged - 1].1.max(end)
        } else {
            spans[merged] = (start, end);
            merged += 1;
        }
    }
    spans.truncate(merged);
}

pub(super) type Event = (u32, bool, usize);
pub(super) fn row_events(rectangles: &[Rect]) -> Result<Vec<Event>, Error> {
    let mut events = Vec::new();
    events
        .try_reserve_exact(rectangles.len() * 2)
        .map_err(|_| Error::MemoryLimit)?;
    for (id, &(_, top, _, bottom)) in rectangles.iter().enumerate() {
        events.push((top, true, id));
        events.push((bottom, false, id));
    }
    events.sort_unstable();

    Ok(events)
}
