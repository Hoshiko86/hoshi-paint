use super::PassOrder;
use super::kernel::{Axis, encode};
use super::regions::{Event, Rect, SourceRows, merge_spans};
use crate::convert::{coordinate_u32, pixel_index, saturating_u8, size_u64};
use crate::{Color, Error, MemoryReservation, PixelStore, ResizeOptions};
use std::collections::{HashMap, HashSet, VecDeque};

pub(super) const ROW_CACHE_BYTES: usize = 8 * 1024 * 1024;
pub(super) const ROW_CACHE_ENTRIES: usize = 64;
pub(super) struct Row {
    source_y: u32,
    start: u32,
    pixels: Vec<[f64; 4]>,
    _memory: MemoryReservation,
}
fn float_row(length: usize) -> Result<(Vec<[f64; 4]>, MemoryReservation), Error> {
    let memory = MemoryReservation::new(size_u64(length)? * 32)?;
    let mut row = Vec::new();
    row.try_reserve_exact(length)
        .map_err(|_| Error::MemoryLimit)?;
    row.resize(length, [0.0; 4]);
    Ok((row, memory))
}
fn linear_color(c: Color, decoded: &[f64; 256]) -> [f64; 4] {
    let alpha = f64::from(c.a) / 255.;
    [
        decoded[usize::from(c.r)] * alpha,
        decoded[usize::from(c.g)] * alpha,
        decoded[usize::from(c.b)] * alpha,
        alpha,
    ]
}
fn horizontal_row(
    input: &PixelStore,
    source_y: u32,
    range: (u32, u32),
    transposed: bool,
    weights: &Axis,
    decoded: &[f64; 256],
    source_rows: &HashMap<u32, Vec<(u32, u32)>>,
) -> Result<Row, Error> {
    let (start, end) = range;
    let (mut pixels, memory) = float_row(pixel_index(end - start)?)?;
    let base = linear_color(input.background(), decoded);
    let Some(spans) = source_rows.get(&(source_y / crate::TILE_SIZE)) else {
        pixels.fill(base);
        return Ok(Row {
            source_y,
            start,
            pixels,
            _memory: memory,
        });
    };
    for (offset, p) in pixels.iter_mut().enumerate() {
        let weights = weights.weights(pixel_index(start)? + offset);
        if weights.len() > 1024 {
            // Wide filters are background plus the weighted deviation of
            // allocated tiles, rather than a scan through implicit pixels.
            *p = base;
            for &(left, right) in spans {
                let left = pixel_index(left)?;
                let right = pixel_index(right)?;
                let lo = weights.partition_point(|&(x, _)| x < left);
                let hi = weights.partition_point(|&(x, _)| x < right);
                for &(source_x, weight) in &weights[lo..hi] {
                    let c = if transposed {
                        input.get(source_y, coordinate_u32(source_x))
                    } else {
                        input.get(coordinate_u32(source_x), source_y)
                    };
                    let sample = linear_color(c, decoded);
                    for channel in 0..4 {
                        p[channel] += (sample[channel] - base[channel]) * weight;
                    }
                }
            }
        } else {
            for &(source_x, weight) in weights {
                let c = if transposed {
                    input.get(source_y, coordinate_u32(source_x))
                } else {
                    input.get(coordinate_u32(source_x), source_y)
                };
                let sample = linear_color(c, decoded);
                for channel in 0..4 {
                    p[channel] += sample[channel] * weight;
                }
            }
        }
    }
    Ok(Row {
        source_y,
        start,
        pixels,
        _memory: memory,
    })
}
fn filtered_color(p: [f64; 4], gamma: bool) -> Color {
    let alpha = p[3].clamp(0.0, 1.0);
    let a = saturating_u8((alpha * 255.0).round());
    if a == 0 {
        return Color::TRANSPARENT;
    }
    Color::rgba(
        // Unpremultiply before clamping coverage. Sharp filters may overshoot
        // alpha1; dividing by the clipped value would saturate otherwise-constant
        // RGB along translucent edges.
        encode(p[0] / p[3], gamma),
        encode(p[1] / p[3], gamma),
        encode(p[2] / p[3], gamma),
        a,
    )
}

pub(super) struct Filter<'a> {
    pub(super) input: &'a PixelStore,
    pub(super) order: PassOrder,
    pub(super) options: ResizeOptions,
    pub(super) axes: Option<(Axis, Axis)>,
    pub(super) decoded: [f64; 256],
    pub(super) source_rows: &'a SourceRows,
}

#[derive(Default)]
struct RowCache {
    rows: VecDeque<Row>,
    bytes: usize,
}

impl Filter<'_> {
    pub(super) fn scan(
        &self,
        rectangles: &[Rect],
        events: &[Event],
        output: &mut PixelStore,
    ) -> Result<(), Error> {
        let mut active = HashSet::new();
        active
            .try_reserve(rectangles.len())
            .map_err(|_| Error::MemoryLimit)?;
        let mut intervals = Vec::new();
        intervals
            .try_reserve_exact(rectangles.len())
            .map_err(|_| Error::MemoryLimit)?;
        let _cache_metadata =
            MemoryReservation::new(size_u64(ROW_CACHE_ENTRIES * std::mem::size_of::<Row>())?)?;

        let mut cache = RowCache::default();
        cache
            .rows
            .try_reserve_exact(ROW_CACHE_ENTRIES)
            .map_err(|_| Error::MemoryLimit)?;
        let mut position = 0;
        while position < events.len() {
            let y = events[position].0;
            while position < events.len() && events[position].0 == y {
                let (_, add, id) = events[position];
                if add {
                    active.insert(id);
                } else {
                    active.remove(&id);
                }
                position += 1;
            }
            let next_y = events.get(position).map_or(self.order.target.1, |e| e.0);
            if active.is_empty() {
                continue;
            }
            intervals.clear();
            intervals.extend(
                active
                    .iter()
                    .map(|&id| (rectangles[id].0, rectangles[id].2)),
            );

            merge_spans(&mut intervals);
            for dy in y..next_y {
                for &span in &intervals {
                    self.vertical_row(output, dy, span, &mut cache)?;
                }
            }
        }
        Ok(())
    }

    fn vertical_row(
        &self,
        output: &mut PixelStore,
        dy: u32,
        (start, end): (u32, u32),
        cache: &mut RowCache,
    ) -> Result<(), Error> {
        let (sw, sh) = self.order.source;
        let (dw, dh) = self.order.target;
        let Some((xweights, yweights)) = &self.axes else {
            let sy = (((u64::from(dy) * 2 + 1) * u64::from(sh)) / (u64::from(dh) * 2))
                .min(u64::from(sh - 1));
            let sy = u32::try_from(sy).map_err(|_| Error::MemoryLimit)?;
            for dx in start..end {
                let sx = (((u64::from(dx) * 2 + 1) * u64::from(sw)) / (u64::from(dw) * 2))
                    .min(u64::from(sw - 1));
                let sx = u32::try_from(sx).map_err(|_| Error::MemoryLimit)?;
                output.set(dx, dy, self.input.get(sx, sy))?;
            }
            return Ok(());
        };
        let (mut row, _row_memory) = float_row(pixel_index(end - start)?)?;
        let vertical_weights = yweights.weights(pixel_index(dy)?);
        let sparse_vertical = vertical_weights.len() > 1024;
        let base = linear_color(self.input.background(), &self.decoded);
        if sparse_vertical {
            row.fill(base);
        }
        for &(sy, weight) in vertical_weights {
            let sy = coordinate_u32(sy);
            if sparse_vertical && !self.source_rows.contains_key(&(sy / crate::TILE_SIZE)) {
                continue;
            }

            let index = self.cached_horizontal(cache, sy, (start, end), row.len(), xweights)?;
            for (p, sample) in row.iter_mut().zip(&cache.rows[index].pixels) {
                for channel in 0..4 {
                    let value = if sparse_vertical {
                        sample[channel] - base[channel]
                    } else {
                        sample[channel]
                    };
                    p[channel] += value * weight;
                }
            }
        }
        for (offset, p) in row.into_iter().enumerate() {
            let dx = start + coordinate_u32(offset);
            let (x, y) = if self.order.transposed {
                (dy, dx)
            } else {
                (dx, dy)
            };
            output.set(x, y, filtered_color(p, self.options.gamma_correction))?;
        }

        Ok(())
    }

    fn cached_horizontal(
        &self,
        cache: &mut RowCache,
        sy: u32,
        (start, end): (u32, u32),
        length: usize,
        xweights: &Axis,
    ) -> Result<usize, Error> {
        let cached = cache
            .rows
            .iter()
            .position(|r| r.source_y == sy && r.start == start && r.pixels.len() == length);
        let index = if let Some(index) = cached {
            index
        } else {
            let bytes = length * 32;
            while cache.bytes + bytes > ROW_CACHE_BYTES || cache.rows.len() >= ROW_CACHE_ENTRIES {
                let Some(old) = cache.rows.pop_front() else {
                    break;
                };
                cache.bytes -= old.pixels.len() * 32;
            }
            let horizontal = horizontal_row(
                self.input,
                sy,
                (start, end),
                self.order.transposed,
                xweights,
                &self.decoded,
                self.source_rows,
            )?;
            cache.bytes += bytes;
            cache.rows.push_back(horizontal);
            cache.rows.len() - 1
        };

        Ok(index)
    }
}
