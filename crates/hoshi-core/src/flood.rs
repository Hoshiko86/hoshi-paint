//! Shared binary coverage and pixel-edge geometry for selection and filling.

use crate::{
    Color, MemoryReservation, TILE_SIZE,
    mask::{MaskStore, TileView},
    polygon::PolygonSet,
};
use std::ops::Range;

/// Which matching pixels belong to the fill.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FloodMode {
    /// Only the four-connected region containing the seed.
    Contiguous,
    /// All matching pixels on the canvas.
    Global,
}

/// Premultiplication scales RGB by each pixel's own alpha before comparison.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToleranceAlpha {
    /// Scale RGB by alpha for nonzero tolerances.
    Premultiplied,
    /// Compare unscaled channels.
    Straight,
}

/// Inclusive percentage of the maximum RGBA channel difference.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tolerance(u8);

impl Tolerance {
    /// The 50 % default used by flood tools.
    pub const DEFAULT: Self = Self(50);

    /// Rejects percentages above 100.
    pub fn new(percent: u8) -> Result<Self, Error> {
        if percent > 100 {
            return Err(Error::InvalidTolerance(percent));
        }
        Ok(Self(percent))
    }

    /// Returns whether the tolerance matches every pixel.
    pub(crate) fn is_full(self) -> bool {
        self.0 == 100
    }

    fn matches(self, seed: Color, pixel: Color, alpha: ToleranceAlpha) -> bool {
        if self.0 == 0 {
            return seed == pixel;
        }
        // Keep products exact, including when alpha is very small.
        let scale = |c: Color| match alpha {
            ToleranceAlpha::Premultiplied => u32::from(c.a),
            ToleranceAlpha::Straight => 255,
        };
        let delta =
            |a: u8, b: u8| (u32::from(a) * scale(seed)).abs_diff(u32::from(b) * scale(pixel));
        let distance = delta(seed.r, pixel.r)
            .max(delta(seed.g, pixel.g))
            .max(delta(seed.b, pixel.b))
            .max(u32::from(seed.a.abs_diff(pixel.a)) * 255);
        distance * 100 <= u32::from(self.0) * 255 * 255
    }
}

/// Invalid flood inputs or a failure in the underlying core storage.
#[derive(Clone, Copy, Debug, thiserror::Error, PartialEq, Eq)]
pub enum Error {
    /// The seed lies outside the document.
    #[error("seed outside canvas ({x}, {y})")]
    SeedOutsideCanvas { x: u32, y: u32 },
    /// The percentage exceeds 100.
    #[error("invalid tolerance {0}")]
    InvalidTolerance(u8),
    /// A core operation failed.
    #[error(transparent)]
    Core(#[from] crate::Error),
}

/// The sampler fills the supplied slice with the requested columns in order.
pub(crate) fn flood_mask(
    sample: impl Fn(u32, Range<u32>, &mut [Color]),
    width: u32,
    height: u32,
    seed: (u32, u32),
    tolerance: Tolerance,
    mode: FloodMode,
    alpha: ToleranceAlpha,
) -> Result<MaskStore, Error> {
    let (x, y) = seed;
    if x >= width || y >= height {
        return Err(Error::SeedOutsideCanvas { x, y });
    }
    if tolerance.is_full() {
        return Ok(MaskStore::new(width, height, 255));
    }
    let mut row = scratch(width, Color::TRANSPARENT)?;
    let mut color = Color::TRANSPARENT;
    sample(y, x..x + 1, std::slice::from_mut(&mut color));
    let mut mask = MaskStore::new(width, height, 0);
    let mut scan = |mask: &mut MaskStore, y, span: Range<u32>, pending: Option<&mut Vec<_>>| {
        let pixels = row
            .get_mut(span.start as usize..span.end as usize)
            .ok_or(crate::Error::InvalidDimensions)?;
        sample(y, span.clone(), pixels);
        let hit = |x: u32| {
            let Some(pixel) = row.get_mut(x as usize) else {
                return false;
            };
            // Only runs touching a span boundary can need more columns.
            if !span.contains(&x) {
                sample(y, x..x + 1, std::slice::from_mut(pixel));
            }
            tolerance.matches(color, *pixel, alpha)
        };
        discover(mask, y, span.clone(), hit, pending)
    };
    match mode {
        FloodMode::Global => {
            for next in 0..height {
                scan(&mut mask, next, 0..width, None)?;
            }
        }
        FloodMode::Contiguous => {
            let mut visited = scratch(width, 0)?;
            let mut pending = Vec::new();
            scan(&mut mask, y, x..x + 1, Some(&mut pending))?;
            while let Some((span, y)) = pending.pop() {
                for next in [y.checked_sub(1), (y + 1 < height).then_some(y + 1)]
                    .into_iter()
                    .flatten()
                {
                    let flags = visited
                        .get_mut(..span.len())
                        .ok_or(crate::Error::InvalidDimensions)?;
                    mask.get_run(next, span.clone(), flags);
                    // A previously discovered run is maximal, so no new match
                    // can expand into it. Sample only the unvisited groups.
                    let mut start = span.start;
                    for group in flags.chunk_by(|a, b| a == b) {
                        let len = u32::try_from(group.len())
                            .map_err(|_| crate::Error::InvalidDimensions)?;
                        let end = start + len;
                        if group.first() == Some(&0) {
                            scan(&mut mask, next, start..end, Some(&mut pending))?;
                        }
                        start = end;
                    }
                }
            }
        }
    }
    Ok(mask)
}

fn scratch<T: Copy>(width: u32, value: T) -> Result<Vec<T>, crate::Error> {
    let mut row = Vec::new();
    row.try_reserve_exact(width as usize)
        .map_err(|_| crate::Error::MemoryLimit)?;
    row.resize(width as usize, value);
    Ok(row)
}

fn discover(
    mask: &mut MaskStore,
    y: u32,
    span: Range<u32>,
    mut hit: impl FnMut(u32) -> bool,
    mut pending: Option<&mut Vec<(Range<u32>, u32)>>,
) -> Result<(), crate::Error> {
    let mut x = span.start;
    while x < span.end {
        if !hit(x) {
            x += 1;
            continue;
        }
        let mut left = x;
        while left > 0 && hit(left - 1) {
            left -= 1;
        }
        x += 1;
        while hit(x) {
            x += 1;
        }
        mask.set_run(y, left..x, 255)?;
        if let Some(queue) = &mut pending {
            queue
                .try_reserve(1)
                .map_err(|_| crate::Error::MemoryLimit)?;
            queue.push((left..x, y));
        }
    }
    Ok(())
}

// Signed coordinates leave space for a one-pixel border even at u32::MAX.
type Point = (i64, i64);

/// Converts a pixel-edge coordinate (0..=MAX_DIMENSION) to `f64` without loss.
fn edge_coordinate(value: i64) -> Result<f64, crate::Error> {
    i32::try_from(value)
        .map(f64::from)
        .map_err(|_| crate::Error::InvalidDimensions)
}

fn inside(mask: &MaskStore, x: i64, y: i64) -> bool {
    match (u32::try_from(x), u32::try_from(y)) {
        (Ok(x), Ok(y)) => mask.get(x, y) != 0,
        _ => false,
    }
}

/// Traces nonzero pixels with opposite winding around holes.
/// Keep the returned reservation until the traced coordinates are dropped.
pub(crate) fn trace(mask: &MaskStore) -> Result<(PolygonSet, MemoryReservation), Error> {
    let Some(bounds) = mask.covered_bounds() else {
        return Ok((
            PolygonSet::from_canonical_contours(Vec::new())?,
            MemoryReservation::new(0)?,
        ));
    };
    let mut starts = Vec::new();
    let edges = scan_rows(mask, bounds, &mut starts)?;
    let reservation =
        MemoryReservation::new(edges.checked_mul(16).ok_or(crate::Error::MemoryLimit)?)?;
    let mut contours = Vec::new();
    // Clear eastbound starts in place as walks visit them. Only rows with
    // candidates occupy space, and the remaining rows stay sorted by tile.
    let mut remaining = starts.as_mut_slice();
    while let Some(&((_, tx, y), bits)) = remaining.first() {
        if bits == 0 {
            remaining = remaining
                .get_mut(1..)
                .ok_or(crate::Error::InvalidDimensions)?;
            continue;
        }
        let x = tx * TILE_SIZE + bits.trailing_zeros();
        // Bound per-island allocations before building millions of tiny paths.
        const MAX_CONTOURS: usize = 65_536;
        if contours.len() >= MAX_CONTOURS {
            return Err(crate::Error::MemoryLimit.into());
        }
        contours
            .try_reserve(1)
            .map_err(|_| crate::Error::MemoryLimit)?;
        contours.push(walk(mask, (i64::from(x), i64::from(y)), |(x, y)| {
            let x = u32::try_from(x).map_err(|_| crate::Error::InvalidDimensions)?;
            let y = u32::try_from(y).map_err(|_| crate::Error::InvalidDimensions)?;
            let key = (y / TILE_SIZE, x / TILE_SIZE, y);
            let (_, flags) = remaining
                .binary_search_by_key(&key, |&(k, _)| k)
                .ok()
                .and_then(|index| remaining.get_mut(index))
                .ok_or(crate::Error::InvalidDimensions)?;
            *flags &= !(1u128 << (x % TILE_SIZE));
            Ok(())
        })?);
    }
    Ok((PolygonSet::from_canonical_contours(contours)?, reservation))
}

// A tile-major key (tile y, tile x, pixel y) and its eastbound run starts.
type StartRow = ((u32, u32, u32), u128);

fn scan_rows(
    mask: &MaskStore,
    (left, top, right, bottom): (u32, u32, u32, u32),
    starts: &mut Vec<StartRow>,
) -> Result<u64, crate::Error> {
    let mut edges = 0u64;
    // Preserve tile-major order, including when a loop spans multiple tiles.
    for ty in top / TILE_SIZE..bottom.div_ceil(TILE_SIZE) {
        for tx in left / TILE_SIZE..right.div_ceil(TILE_SIZE) {
            if matches!(mask.tile(tx, ty), TileView::Background(0)) {
                continue;
            }
            let first = (ty * TILE_SIZE).max(top);
            let end = (ty * TILE_SIZE).saturating_add(TILE_SIZE).min(bottom);
            let row = |y| tile_row(mask, tx * TILE_SIZE, right, y);
            let mut above = if first > top {
                row(first - 1)?
            } else {
                (0, false)
            };
            let mut current = row(first)?;
            for y in first..end {
                let below = if y + 1 < bottom {
                    row(y + 1)?
                } else {
                    (0, false)
                };
                let (bits, left_pixel) = current;
                // Each horizontal covered run contributes two vertical edges.
                // Carry the preceding tile's last pixel across the seam.
                let runs = bits & !((bits << 1) | u128::from(left_pixel));
                let east = bits & !above.0;
                let west = bits & !below.0;
                let count = 2 * runs.count_ones() + east.count_ones() + west.count_ones();
                edges = edges
                    .checked_add(u64::from(count))
                    .ok_or(crate::Error::MemoryLimit)?;

                let preceding = left_pixel && !above.1;
                let candidates = east & !((east << 1) | u128::from(preceding));
                if candidates != 0 {
                    starts
                        .try_reserve(1)
                        .map_err(|_| crate::Error::MemoryLimit)?;
                    starts.push(((ty, tx, y), candidates));
                }
                above = current;
                current = below;
            }
        }
    }
    Ok(edges)
}

// Pack a tile row into one word, with bit zero at the left. The extra
// column supplies the preceding pixel for runs crossing a tile boundary.
fn tile_row(mask: &MaskStore, x: u32, right: u32, y: u32) -> Result<(u128, bool), crate::Error> {
    const _: () = assert!(TILE_SIZE == u128::BITS);
    let mut bytes = [0; TILE_SIZE as usize + 1];

    let columns = x.saturating_sub(1)..x.saturating_add(TILE_SIZE).min(right);
    let offset = usize::from(x == 0);
    let dst = bytes
        .get_mut(offset..offset + columns.len())
        .ok_or(crate::Error::InvalidDimensions)?;
    mask.get_run(y, columns, dst);
    let [left, row @ ..] = bytes;
    let bits = if row == [255; TILE_SIZE as usize] {
        u128::MAX
    } else if row == [0; TILE_SIZE as usize] {
        0
    } else {
        row.iter()
            .rev()
            .fold(0, |bits, &byte| (bits << 1) | u128::from(byte != 0))
    };
    Ok((bits, left != 0))
}

// Follow directed edges with the filled pixel on the right. At diagonal
// contacts turn right first so four-connected islands stay separate.
fn walk(
    mask: &MaskStore,
    start: Point,
    mut visit: impl FnMut(Point) -> Result<(), crate::Error>,
) -> Result<Vec<(f64, f64)>, crate::Error> {
    let mut contour = Vec::new();
    let (mut x, mut y) = start;
    let (mut dx, mut dy) = (1, 0);
    loop {
        x += dx;
        y += dy;
        // Pixel to the right of the next straight edge, then its left neighbour.
        let col = x + (dx - dy - 1) / 2;
        let row = y + (dy + dx - 1) / 2;
        if !inside(mask, col, row) {
            (dx, dy) = (-dy, dx);
        } else if inside(mask, col + dy, row - dx) {
            (dx, dy) = (dy, -dx);
        } else {
            continue;
        }
        contour
            .try_reserve(1)
            .map_err(|_| crate::Error::MemoryLimit)?;
        contour.push((edge_coordinate(x)?, edge_coordinate(y)?));
        if dx == 1 {
            visit((x, y))?;
            if (x, y) == start {
                break;
            }
        }
    }
    Ok(contour)
}

#[cfg(test)]
mod tests {
    use super::*;
    use FloodMode::{Contiguous, Global};
    use ToleranceAlpha::{Premultiplied, Straight};

    const BLACK: Color = Color::rgba(0, 0, 0, 255);
    const WHITE: Color = Color::rgba(255, 255, 255, 255);

    // Adapt the existing pixel fixtures to the scanline interface.
    fn flood_mask(
        sample: impl Fn(u32, u32) -> Color,
        width: u32,
        height: u32,
        seed: (u32, u32),
        tolerance: Tolerance,
        mode: FloodMode,
        alpha: ToleranceAlpha,
    ) -> Result<MaskStore, Error> {
        super::flood_mask(
            |y, columns, row| {
                for (x, pixel) in columns.zip(row) {
                    *pixel = sample(x, y);
                }
            },
            width,
            height,
            seed,
            tolerance,
            mode,
            alpha,
        )
    }

    #[test]
    fn scanlines_match_pixel_flood_at_tolerance_and_tile_boundaries() {
        let width = TILE_SIZE + 7;
        let height = TILE_SIZE + 1;
        for (seed, candidates) in [
            (
                BLACK,
                vec![
                    Color::rgba(127, 0, 0, 255),
                    Color::rgba(0, 128, 0, 255),
                    WHITE,
                    Color::rgba(0, 0, 0, 127),
                    Color::rgba(0, 0, 51, 255),
                    Color::rgba(0, 0, 52, 255),
                ],
            ),
            (Color::rgba(0, 0, 0, 64), vec![Color::rgba(255, 0, 0, 64)]),
            (Color::TRANSPARENT, vec![Color::rgba(1, 0, 0, 0)]),
        ] {
            let pixel = |x: u32, y: u32| {
                if y == TILE_SIZE - 1 || x == 0 {
                    seed
                } else if x == TILE_SIZE - 1 || y == 0 {
                    WHITE
                } else {
                    candidates[(x + y) as usize % candidates.len()]
                }
            };
            for percent in [0, 20, 50, 100] {
                let tolerance = Tolerance::new(percent).unwrap();
                for alpha in [Premultiplied, Straight] {
                    for mode in [Global, Contiguous] {
                        let start = (TILE_SIZE, TILE_SIZE - 1);
                        let actual =
                            flood_mask(pixel, width, height, start, tolerance, mode, alpha)
                                .unwrap();
                        let mut expected = MaskStore::new(width, height, 0);
                        let mut stack = vec![start];
                        if mode == Global {
                            stack.extend((0..height).flat_map(|y| (0..width).map(move |x| (x, y))));
                        }
                        while let Some((x, y)) = stack.pop() {
                            if x >= width
                                || y >= height
                                || expected.get(x, y) != 0
                                || !tolerance.matches(seed, pixel(x, y), alpha)
                            {
                                continue;
                            }
                            expected.set_max(x, y, 255).unwrap();
                            if mode == Contiguous {
                                stack.extend([
                                    (x.saturating_sub(1), y),
                                    (x + 1, y),
                                    (x, y.saturating_sub(1)),
                                    (x, y + 1),
                                ]);
                            }
                        }
                        assert_eq!(actual.covered_bounds(), expected.covered_bounds());
                        for y in 0..height {
                            for x in 0..width {
                                assert_eq!(
                                    actual.get(x, y),
                                    expected.get(x, y),
                                    "{mode:?} {alpha:?} {percent} at {x},{y}"
                                );
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn contiguous_sampling_stops_at_the_first_mismatch_on_each_side() {
        let mask = flood_mask(
            |x, y| {
                let radius = y + 1;
                assert!(x.abs_diff(50) <= radius + 1);
                if x.abs_diff(50) <= radius {
                    BLACK
                } else {
                    WHITE
                }
            },
            100,
            3,
            (50, 0),
            Tolerance::new(0).unwrap(),
            Contiguous,
            Straight,
        )
        .unwrap();
        assert_eq!(mask.covered_bounds(), Some((47, 0, 54, 3)));
    }

    #[test]
    fn checkerboard_and_barrier() {
        let rows = ["1010010", "0100101", "1110010", "0100101"];
        let connected = ["0000000", "0100000", "1110000", "0100000"];
        for (mode, expected) in [(Contiguous, connected), (Global, rows)] {
            let mask = flood_mask(
                |x, y| {
                    if rows[y as usize].as_bytes()[x as usize] == b'1' {
                        BLACK
                    } else {
                        WHITE
                    }
                },
                7,
                4,
                (1, 2),
                Tolerance::new(0).unwrap(),
                mode,
                Straight,
            )
            .unwrap();
            for y in 0..4 {
                for x in 0..7 {
                    let selected = expected[y as usize].as_bytes()[x as usize] == b'1';
                    assert_eq!(mask.get(x, y), if selected { 255 } else { 0 });
                }
            }
        }
    }

    #[test]
    fn inclusive_channel_limits_and_alpha() {
        let pixels = [
            BLACK,
            Color::rgba(127, 0, 0, 255),
            Color::rgba(0, 128, 0, 255),
            WHITE,
            Color::rgba(0, 0, 0, 127),
        ];
        let select = |pixels: &[Color], percent, alpha| {
            let n = pixels.len() as u32;
            let mask = flood_mask(
                |x, _| pixels[x as usize],
                n,
                1,
                (0, 0),
                Tolerance::new(percent).unwrap(),
                Global,
                alpha,
            )
            .unwrap();
            (0..n).map(|x| mask.get(x, 0)).collect::<Vec<_>>()
        };
        assert_eq!(select(&pixels, 0, Straight), [255, 0, 0, 0, 0]);
        assert_eq!(select(&pixels, 50, Straight), [255, 255, 0, 0, 0]);
        assert_eq!(select(&pixels, 100, Straight), [255; 5]);
        // 51/255 is exactly 20%.
        let boundary = [
            BLACK,
            Color::rgba(0, 0, 51, 255),
            Color::rgba(0, 0, 52, 255),
        ];
        assert_eq!(select(&boundary, 20, Straight), [255, 255, 0]);
        let translucent = [Color::rgba(0, 0, 0, 64), Color::rgba(255, 0, 0, 64)];
        assert_eq!(select(&translucent, 50, Straight), [255, 0]);
        assert_eq!(select(&translucent, 50, Premultiplied), [255, 255]);
        assert_eq!(
            select(
                &[Color::TRANSPARENT, Color::rgba(1, 0, 0, 0)],
                0,
                Premultiplied
            ),
            [255, 0]
        );
        assert!(matches!(
            Tolerance::new(101),
            Err(Error::InvalidTolerance(101))
        ));
    }

    #[test]
    fn invalid_seed_never_samples() {
        for (x, y) in [(2, 0), (0, 2)] {
            let result = flood_mask(
                |_, _| panic!(),
                2,
                2,
                (x, y),
                Tolerance::new(0).unwrap(),
                Contiguous,
                Straight,
            );
            assert_eq!(result.err(), Some(Error::SeedOutsideCanvas { x, y }));
        }
    }

    #[test]
    fn every_three_by_three_mask_round_trips_including_rings_and_diagonals() {
        for bits in 0u16..512 {
            let mut mask = MaskStore::new(3, 3, 0);
            for i in 0..9 {
                if bits & (1 << i) != 0 {
                    mask.set_max(i % 3, i / 3, 255).unwrap();
                }
            }
            let (shape, _reservation) = trace(&mask).unwrap();
            if bits == 0b111_101_111 || bits == 0b100_010_000 {
                assert_eq!(shape.contours().count(), 2);
            }
            for y in 0..3 {
                for x in 0..3 {
                    assert_eq!(
                        shape.contains(f64::from(x) + 0.5, f64::from(y) + 0.5),
                        mask.get(x, y) != 0,
                        "{bits:09b} at {x},{y}"
                    );
                }
            }
        }
    }

    #[test]
    fn checkerboard_with_too_many_islands_stops_during_tracing() {
        // 257 rows of 256 separate islands exceeds the 65,536 contour limit.
        let mask = flood_mask(
            |x, y| {
                if (x + y).is_multiple_of(2) {
                    BLACK
                } else {
                    WHITE
                }
            },
            512,
            257,
            (0, 0),
            Tolerance::new(0).unwrap(),
            Global,
            Straight,
        )
        .unwrap();
        assert_eq!(
            trace(&mask).err(),
            Some(Error::Core(crate::Error::MemoryLimit))
        );
    }

    #[test]
    fn sparse_islands_and_a_run_across_tile_boundaries() {
        let end = 4 * TILE_SIZE;
        let mask = flood_mask(
            |x, y| {
                if (x.abs_diff(TILE_SIZE) <= 1 && y.abs_diff(TILE_SIZE) <= 1)
                    || (x, y) == (end, end)
                {
                    BLACK
                } else {
                    WHITE
                }
            },
            end + 1,
            end + 1,
            (end, end),
            Tolerance::new(0).unwrap(),
            Global,
            Straight,
        )
        .unwrap();
        assert_eq!(mask.stored_tile_count(), 5);
        let (shape, _reservation) = trace(&mask).unwrap();
        assert_eq!(shape.contours().count(), 2);
        for i in [TILE_SIZE - 1, TILE_SIZE, TILE_SIZE + 1, end] {
            let centre = f64::from(i) + 0.5;
            assert!(shape.contains(centre, centre));
        }
        assert!(!shape.contains(f64::from(end - 1), f64::from(end - 1)));
    }

    #[test]
    fn uniform_layer_fits_mask_budget() {
        // Isolate the process-wide budget from concurrent tests.
        const CHILD: &str = "HOSHI_FLOOD_BUDGET_TEST";
        if std::env::var_os(CHILD).is_none() {
            let output = std::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "flood::tests::uniform_layer_fits_mask_budget",
                    "--nocapture",
                ])
                .env(CHILD, "1")
                .output()
                .unwrap();
            let stdout = String::from_utf8_lossy(&output.stdout);
            let stderr = String::from_utf8_lossy(&output.stderr);
            assert!(
                output.status.success() && stdout.contains("running 1 test"),
                "{stdout}\n{stderr}"
            );
            return;
        }
        const N: u32 = 16_384;
        let bytes = u64::from(N) * u64::from(N);
        crate::configure_memory_budget(bytes).unwrap();
        let layer = crate::PixelStore::new(N, N, WHITE);
        let mask = flood_mask(
            |x, y| layer.get(x, y),
            N,
            N,
            (N / 2, N / 2),
            Tolerance::new(0).unwrap(),
            Contiguous,
            Premultiplied,
        )
        .unwrap();
        assert_eq!(mask.covered_bounds(), Some((0, 0, N, N)));
        assert_eq!(
            crate::memory_usage(),
            mask.stored_tile_count() as u64 * u64::from(crate::TILE_SIZE).pow(2)
        );
        drop(mask);
        assert_eq!(crate::memory_usage(), 0);

        let solid = MaskStore::new(3, 2, 255);
        crate::configure_memory_budget(10 * 16 - 1).unwrap();
        assert_eq!(
            trace(&solid).err(),
            Some(Error::Core(crate::Error::MemoryLimit))
        );
        crate::configure_memory_budget(10 * 16).unwrap();
        {
            let (shape, _reservation) = trace(&solid).unwrap();
            assert_eq!(shape.contours().count(), 1);
            assert_eq!(crate::memory_usage(), 10 * 16);
        }
        assert_eq!(crate::memory_usage(), 0);
    }

    // Original tile-major pixel scan, independent of row packing and start tracking.
    fn pixel_trace(mask: &MaskStore) -> Result<(PolygonSet, MemoryReservation), Error> {
        let Some((left, top, right, bottom)) = mask.covered_bounds() else {
            return Ok((
                PolygonSet::from_canonical_contours(Vec::new())?,
                MemoryReservation::new(0)?,
            ));
        };
        // Skip unstored zero tiles between distant islands, in deterministic order.
        let pixels = || {
            (top / TILE_SIZE..bottom.div_ceil(TILE_SIZE))
                .flat_map(move |ty| {
                    (left / TILE_SIZE..right.div_ceil(TILE_SIZE)).filter_map(move |tx| {
                        let tile = mask.tile(tx, ty);
                        (!matches!(tile, TileView::Background(0))).then_some((
                            tx * TILE_SIZE,
                            ty * TILE_SIZE,
                            tile,
                        ))
                    })
                })
                .flat_map(move |(ox, oy, tile)| {
                    (0..(bottom - oy).min(TILE_SIZE)).flat_map(move |y| {
                        (0..(right - ox).min(TILE_SIZE)).filter_map(move |x| {
                            (tile.get(x, y) != 0).then_some((i64::from(ox + x), i64::from(oy + y)))
                        })
                    })
                })
        };
        let mut edges = 0u64;
        for (x, y) in pixels() {
            for (a, b) in [(x - 1, y), (x + 1, y), (x, y - 1), (x, y + 1)] {
                if !inside(mask, a, b) {
                    edges = edges.checked_add(1).ok_or(crate::Error::MemoryLimit)?;
                }
            }
        }
        let reservation =
            MemoryReservation::new(edges.checked_mul(16).ok_or(crate::Error::MemoryLimit)?)?;
        let mut visited = std::collections::HashSet::new();
        let mut contours = Vec::new();
        for (x, y) in pixels() {
            // Every loop has an eastbound segment. Only its first vertex is a start.
            if inside(mask, x, y - 1)
                || (inside(mask, x - 1, y) && !inside(mask, x - 1, y - 1))
                || visited.contains(&(x, y))
            {
                continue;
            }
            // Bound per-island allocations before building millions of tiny paths.
            const MAX_CONTOURS: usize = 65_536;
            if contours.len() >= MAX_CONTOURS {
                return Err(crate::Error::MemoryLimit.into());
            }
            contours
                .try_reserve(1)
                .map_err(|_| crate::Error::MemoryLimit)?;
            contours.push(walk(mask, (x, y), |point| {
                visited
                    .try_reserve(1)
                    .map_err(|_| crate::Error::MemoryLimit)?;
                visited.insert(point);
                Ok(())
            })?);
        }
        Ok((PolygonSet::from_canonical_contours(contours)?, reservation))
    }

    #[test]
    fn row_trace_matches_pixel_trace_in_contour_and_vertex_order() {
        fn compare(mask: &MaskStore) {
            let (expected, _old) = pixel_trace(mask).unwrap();
            let (actual, _new) = trace(mask).unwrap();
            assert_eq!(
                actual.contours().collect::<Vec<_>>(),
                expected.contours().collect::<Vec<_>>()
            );
        }
        let check = |width, height, covered: &mut dyn FnMut(u32, u32) -> bool| {
            let mut mask = MaskStore::new(width, height, 0);
            for y in 0..height {
                for x in 0..width {
                    if covered(x, y) {
                        mask.set_max(x, y, 255).unwrap();
                    }
                }
            }
            compare(&mask);
        };
        for bits in 0u16..512 {
            check(3, 3, &mut |x, y| bits & (1 << (3 * y + x)) != 0);
        }
        compare(&MaskStore::new(1, 1, 255));
        compare(&MaskStore::new(129, 257, 255));
        check(129, 257, &mut |x, y| (x + y).is_multiple_of(2));
        check(257, 257, &mut |x, y| x == y || x + y == 256);
        check(
            259,
            259,
            &mut |x, y| matches!(x.abs_diff(129).max(y.abs_diff(129)), 50..=60 | 120..=129),
        );
        let mut islands = MaskStore::new(16384, 16384, 0);
        for (x, y) in [(10, 90), (16383, 3), (127, 127), (128, 127), (0, 16383)] {
            islands.set_max(x, y, 1).unwrap();
        }
        compare(&islands);
        let mut seed = 1168u32;
        check(300, 300, &mut |_, _| {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            seed >> 31 != 0
        });
    }
}
