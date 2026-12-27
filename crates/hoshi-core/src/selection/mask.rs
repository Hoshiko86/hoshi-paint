use super::{ClipQuality, Selection};
use crate::convert::{channel_u8, pixel_index, saturating_u32};
use crate::mask::MaskStore;
use crate::{Error, MemoryReservation};

/// An oriented non-horizontal contour edge and its active vertical interval.
struct EdgeEntry {
    a: (f64, f64),
    b: (f64, f64),
    min_y: f64,
    max_y: f64,
}

type ActiveEntry<'a> = &'a EdgeEntry;

impl Selection {
    /// Builds fresh sparse coverage; failures discard the partially constructed mask.
    pub(crate) fn mask(&self, q: ClipQuality) -> Result<MaskStore, Error> {
        let mut mask = MaskStore::new(self.canvas.0, self.canvas.1, 0);
        let (left, top, right, bottom) = self.bounds;
        let samples = match q {
            ClipQuality::Aliased => 1,
            ClipQuality::Antialiased => 4,
        };
        let edges = self.edges().filter(|(a, b)| a.1 != b.1).count();
        let width = pixel_index(right - left)?;
        let bytes = [
            std::mem::size_of::<EdgeEntry>(),
            std::mem::size_of::<ActiveEntry<'_>>(),
            std::mem::size_of::<(f64, i64)>(),
        ]
        .into_iter()
        .try_fold(width, |bytes, size| {
            edges
                .checked_mul(size)
                .and_then(|size| bytes.checked_add(size))
                .ok_or(Error::MemoryLimit)
        })?;
        let _scratch =
            MemoryReservation::new(u64::try_from(bytes).map_err(|_| Error::MemoryLimit)?)?;
        if self.is_integer_rectangle() {
            for y in top..bottom {
                mask.set_run(y, left..right, 255)?;
            }
            return Ok(mask);
        }
        let table = self.edge_table(edges)?;
        let mut pending = table.as_slice();
        let mut active = scratch_vec(edges)?;
        let mut crossings = scratch_vec(edges)?;
        let mut counts = scratch_vec(width)?;
        counts.resize(width, 0_u8);
        for y in top..bottom {
            counts.fill(0);
            for sy in 0..samples {
                Self::crossings(
                    f64::from(y) + (f64::from(sy) + 0.5) / f64::from(samples),
                    &mut pending,
                    &mut active,
                    &mut crossings,
                );
                count_spans(&crossings, samples, left, right, &mut counts);
            }
            write_runs(&mut mask, y, left, &counts, samples * samples)?;
        }
        Ok(mask)
    }

    fn is_integer_rectangle(&self) -> bool {
        let mut contours = self.contours();
        let Some(&[a, b, c, d]) = contours.next() else {
            return false;
        };
        // Opposite corners determine the two possible traversal orders.
        let p = (a.0, c.1);
        let q = (c.0, a.1);
        contours.next().is_none()
            && a.0 != c.0
            && a.1 != c.1
            && ((b == p && d == q) || (b == q && d == p))
            && [a.0, a.1, c.0, c.1].iter().all(|v| v.fract() == 0.)
    }

    /// Iterates every closed contour edge in its original traversal direction.
    pub(super) fn edges(&self) -> impl Iterator<Item = ((f64, f64), (f64, f64))> {
        self.contours().flat_map(|contour| {
            contour
                .iter()
                .copied()
                .zip(contour.iter().copied().cycle().skip(1))
                .take(contour.len())
        })
    }

    /// Reserves non-horizontal edges once and sorts them by their minimum height.
    fn edge_table(&self, capacity: usize) -> Result<Vec<EdgeEntry>, Error> {
        let mut table = scratch_vec(capacity)?;
        for (a, b) in self.edges().filter(|(a, b)| a.1 != b.1) {
            table.push(EdgeEntry {
                a,
                b,
                min_y: a.1.min(b.1),
                max_y: a.1.max(b.1),
            });
        }
        table.sort_unstable_by(|l, r| l.min_y.total_cmp(&r.min_y));
        Ok(table)
    }

    fn crossings<'a>(
        y: f64,
        pending: &mut &'a [EdgeEntry],
        active: &mut Vec<ActiveEntry<'a>>,
        crossings: &mut Vec<(f64, i64)>,
    ) {
        while let Some((edge, rest)) = pending.split_first() {
            if edge.min_y > y {
                break;
            }
            active.push(edge);
            *pending = rest;
        }
        active.retain(|edge| edge.max_y > y);
        crossings.clear();
        for edge in active {
            let (a, b) = (edge.a, edge.b);
            crossings.push((
                a.0 + (y - a.1) * (b.0 - a.0) / (b.1 - a.1),
                if b.1 > a.1 { 1 } else { -1 },
            ));
        }
        crossings.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
    }
}

fn write_runs(
    mask: &mut MaskStore,
    y: u32,
    mut x: u32,
    mut counts: &[u8],
    total: u32,
) -> Result<(), Error> {
    while let Some(&count) = counts.first() {
        // Compare long uniform interiors a block at a time, then find the
        // exact boundary in the first mixed block or the short tail.
        let mut rest = counts;
        while let Some((block, tail)) = rest.split_first_chunk::<32>() {
            if *block != [count; 32] {
                break;
            }
            rest = tail;
        }
        while let Some((&value, tail)) = rest.split_first() {
            if value != count {
                break;
            }
            rest = tail;
        }
        let len = counts.len() - rest.len();
        let end = x + u32::try_from(len).map_err(|_| Error::MemoryLimit)?;
        if count != 0 {
            let coverage = (u32::from(count) * 255 + total / 2) / total;
            mask.set_run(y, x..end, channel_u8(coverage))?;
        }
        counts = rest;
        x = end;
    }
    Ok(())
}

/// Allocates an empty scratch buffer with a fallible exact reservation.
fn scratch_vec<T>(capacity: usize) -> Result<Vec<T>, Error> {
    let mut buffer = Vec::new();
    buffer
        .try_reserve_exact(capacity)
        .map_err(|_| Error::MemoryLimit)?;
    Ok(buffer)
}

pub(super) fn count_spans(
    crossings: &[(f64, i64)],
    samples: u32,
    left: u32,
    right: u32,
    counts: &mut [u8],
) {
    let mut winding = 0;
    let mut start = 0.0;
    for &(end, sign) in crossings {
        if winding != 0 {
            // In-bounds sample indices are below MAX_DIMENSION * 4.
            let first = saturating_u32(
                (start * f64::from(samples) - 0.5)
                    .ceil()
                    .max(f64::from(left) * f64::from(samples)),
            );
            let last = saturating_u32(
                (end * f64::from(samples) - 0.5)
                    .ceil()
                    .min(f64::from(right) * f64::from(samples)),
            );
            if first < last {
                // Add a full sample row across the span, then remove the
                // uncovered ends. Both corrections can hit the same pixel.
                let start = pixel_index(first / samples - left);
                let end = pixel_index(last.div_ceil(samples) - left);
                if let (Ok(start), Ok(end)) = (start, end)
                    && let Some(span) = counts.get_mut(start..end)
                {
                    let increment = channel_u8(samples);
                    for count in &mut *span {
                        *count += increment;
                    }
                    if let Some(count) = span.first_mut() {
                        *count -= channel_u8(first % samples);
                    }
                    if let Some(count) = span.last_mut() {
                        *count -= channel_u8(last.div_ceil(samples) * samples - last);
                    }
                }
            }
        }
        winding += sign;
        start = end;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::{Affine, Frame, Point};
    use crate::selection::{CombineMode, SelectionShape};

    // Keep the original per-sample accumulation and per-pixel writes independent
    // of both the run encoder and its span arithmetic.
    fn reference(selection: &Selection, quality: ClipQuality) -> MaskStore {
        let mut mask = MaskStore::new(selection.canvas.0, selection.canvas.1, 0);
        let (left, top, right, bottom) = selection.bounds;
        let samples = match quality {
            ClipQuality::Aliased => 1,
            ClipQuality::Antialiased => 4,
        };
        let total = samples * samples;
        let table = selection.edge_table(selection.edges().count()).unwrap();
        let mut pending = table.as_slice();
        let mut active = Vec::new();
        let mut crossings = Vec::new();
        for y in top..bottom {
            let mut counts = vec![0_u32; (right - left) as usize];
            for sy in 0..samples {
                Selection::crossings(
                    f64::from(y) + (f64::from(sy) + 0.5) / f64::from(samples),
                    &mut pending,
                    &mut active,
                    &mut crossings,
                );
                let mut winding = 0;
                let mut first = left * samples;
                for &(x, sign) in &crossings {
                    let last = saturating_u32((x * f64::from(samples) - 0.5).ceil())
                        .clamp(left * samples, right * samples);
                    if winding != 0 {
                        for sample in first..last {
                            counts[(sample / samples - left) as usize] += 1;
                        }
                    }
                    winding += sign;
                    first = last;
                }
            }
            for (x, count) in (left..right).zip(counts) {
                if count != 0 {
                    mask.set_max(x, y, ((count * 255 + total / 2) / total) as u8)
                        .unwrap();
                }
            }
        }
        mask
    }

    fn check(selection: &Selection) {
        for quality in [ClipQuality::Aliased, ClipQuality::Antialiased] {
            let expected = reference(selection, quality);
            let actual = selection.mask(quality).unwrap();
            assert_eq!(actual.covered_bounds(), expected.covered_bounds());
            for y in 0..selection.canvas.1 {
                for x in 0..selection.canvas.0 {
                    assert_eq!(
                        actual.get(x, y),
                        expected.get(x, y),
                        "{quality:?} at {x},{y}"
                    );
                }
            }
        }
    }

    fn select(shape: SelectionShape<'_>, canvas: (u32, u32)) -> Selection {
        Selection::combine(None, shape, CombineMode::Replace, canvas)
            .unwrap()
            .unwrap()
    }

    #[test]
    fn rectangles_and_transforms_match_per_pixel_masks() {
        for canvas in [(1, 1), (129, 257)] {
            let all = select(
                SelectionShape::Rect {
                    x: 0.,
                    y: 0.,
                    width: f64::from(canvas.0),
                    height: f64::from(canvas.1),
                },
                canvas,
            );
            assert!(all.is_integer_rectangle());
            check(&all);
            for transform in [
                Affine::translate(0.25, -0.375),
                Affine::rotate_about(Point::new(0.5, 0.5), 23.),
                Affine::scale(0.75, 0.625),
            ] {
                let moved = all.transformed(&transform).unwrap().unwrap();
                assert!(!moved.is_integer_rectangle());
                check(&moved);
            }
        }
        let rect = select(
            SelectionShape::Rect {
                x: -3.,
                y: 12.,
                width: 100.,
                height: 300.,
            },
            (129, 257),
        );
        let moved = rect
            .transformed(&Affine::translate(5., -2.))
            .unwrap()
            .unwrap();
        assert!(moved.is_integer_rectangle());
        check(&moved);
    }

    #[test]
    fn curved_holed_and_traced_selections_match_per_pixel_masks() {
        let canvas = (129, 257);
        check(&select(
            SelectionShape::Ellipse(Frame {
                center: Point::new(64., 132.),
                width: 121.,
                height: 245.,
                angle_degrees: 14.,
                flip_horizontal: false,
                flip_vertical: false,
            }),
            canvas,
        ));
        let lasso = select(
            SelectionShape::Lasso(&[(0., 0.), (134., 12.), (125., 260.), (1., 253.)]),
            canvas,
        );
        let holed = Selection::combine(
            Some(&lasso),
            SelectionShape::Lasso(&[(16.2, 24.), (92., 85.), (45., 216.)]),
            CombineMode::Exclude,
            canvas,
        )
        .unwrap()
        .unwrap();
        check(&holed);

        let mut wand = MaskStore::new(canvas.0, canvas.1, 0);
        for y in 120..257 {
            wand.set_run(y, if y < 128 { 1..129 } else { 62..68 }, 255)
                .unwrap();
        }
        let (region, _reservation) = crate::flood::trace(&wand).unwrap();
        check(&select(SelectionShape::Traced(&region), canvas));
    }
}
