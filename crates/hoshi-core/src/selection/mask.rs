use super::{ClipQuality, Selection};
use crate::convert::{pixel_index, saturating_u8, saturating_u32};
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
            for (x, &count) in (left..right).zip(&counts) {
                if count != 0 {
                    let total = samples * samples;
                    let coverage = (u32::from(count) * 255 + total / 2) / total;
                    mask.set_max(x, y, saturating_u8(f64::from(coverage)))?;
                }
            }
        }
        Ok(mask)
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
            for sample in first..last {
                if let Some(count) = pixel_index(sample / samples - left)
                    .ok()
                    .and_then(|index| counts.get_mut(index))
                {
                    *count += 1;
                }
            }
        }
        winding += sign;
        start = end;
    }
}
