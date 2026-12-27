//! Row-major rendering from an immutable layer into a fresh sparse store.
use super::{Effect, EffectError, Params, check_values};
use crate::convert::clamped_coordinate;
use crate::{Color, MemoryReservation, PixelStore, TILE_SIZE};

/// Read-only canvas samples for one output tile of a nonempty layer.
pub struct SourceView<'a> {
    source: &'a PixelStore,
    rect: (u32, u32, u32, u32),
    halo: u32,
}

impl SourceView<'_> {
    /// Full canvas dimensions for effects that skip samples beyond the edges.
    pub fn canvas_size(&self) -> (u32, u32) {
        (self.source.width(), self.source.height())
    }

    /// Output bounds (left, top, right, bottom), clipped to the canvas, ends exclusive.
    pub fn tile_rect(&self) -> (u32, u32, u32, u32) {
        self.rect
    }

    /// Requested sampling margin on each side of the output bounds.
    pub fn halo(&self) -> u32 {
        self.halo
    }

    /// Samples absolute canvas coordinates, extending the nearest edge pixel.
    pub fn get(&self, x: i64, y: i64) -> Color {
        self.source.get(
            clamped_coordinate(x, self.source.width() - 1),
            clamped_coordinate(y, self.source.height() - 1),
        )
    }
}

/// Budgeted scratch tile reused across output rectangles.
pub struct TileBuf {
    rect: (u32, u32, u32, u32),
    pixels: Vec<Color>,
    _reservation: MemoryReservation,
}

impl TileBuf {
    fn new() -> Result<Self, EffectError> {
        let count = (TILE_SIZE * TILE_SIZE) as usize;
        let reservation = MemoryReservation::new((count * size_of::<Color>()) as u64)
            .map_err(|_| EffectError::MemoryLimit)?;
        let mut pixels = Vec::new();
        pixels
            .try_reserve_exact(count)
            .map_err(|_| EffectError::MemoryLimit)?;
        pixels.resize(count, Color::TRANSPARENT);
        Ok(Self {
            rect: (0, 0, 0, 0),
            pixels,
            _reservation: reservation,
        })
    }

    /// Yields absolute (x, y, output) in row-major order, omitting edge padding.
    pub fn pixels_mut(&mut self) -> impl Iterator<Item = (u32, u32, &mut Color)> {
        let (left, top, right, bottom) = self.rect;
        (top..bottom)
            .zip(self.pixels.chunks_mut(TILE_SIZE as usize))
            .flat_map(move |(y, row)| (left..right).zip(row).map(move |(x, c)| (x, y, c)))
    }

    fn render(
        &mut self,
        effect: &dyn Effect,
        params: &Params,
        source: &PixelStore,
        halo: u32,
        (tx, ty): (u32, u32),
    ) -> Result<(), EffectError> {
        let (x, y) = (tx * TILE_SIZE, ty * TILE_SIZE);
        self.rect = (
            x,
            y,
            x.saturating_add(TILE_SIZE).min(source.width()),
            y.saturating_add(TILE_SIZE).min(source.height()),
        );
        self.pixels.fill(Color::TRANSPARENT);
        let view = SourceView {
            source,
            rect: self.rect,
            halo,
        };
        effect.render(params, &view, self)
    }
}

/// Synchronous rendering strategy for an immutable layer.
pub trait EffectRenderer {
    /// Same contract as [`render_tiles`]. `None` renders the whole layer.
    fn render(
        &self,
        effect: &dyn Effect,
        params: &Params,
        source: &PixelStore,
        positions: Option<&[(u32, u32)]>,
    ) -> Result<PixelStore, EffectError>;
}

/// Renders tiles sequentially on the calling thread.
pub struct SerialRenderer;

impl EffectRenderer for SerialRenderer {
    fn render(
        &self,
        effect: &dyn Effect,
        params: &Params,
        source: &PixelStore,
        positions: Option<&[(u32, u32)]>,
    ) -> Result<PixelStore, EffectError> {
        render_tiles(effect, params, source, positions)
    }
}

type Positions = Vec<(u32, u32)>;

fn position_buffer(count: usize) -> Result<(Positions, MemoryReservation), EffectError> {
    let bytes = count
        .checked_mul(size_of::<(u32, u32)>())
        .ok_or(EffectError::MemoryLimit)?;
    let reservation = MemoryReservation::new(bytes as u64).map_err(|_| EffectError::MemoryLimit)?;
    let mut positions = Vec::new();
    positions
        .try_reserve_exact(count)
        .map_err(|_| EffectError::MemoryLimit)?;
    Ok((positions, reservation))
}

fn allocated_positions(source: &PixelStore) -> Result<(Positions, MemoryReservation), EffectError> {
    let (mut positions, reservation) = position_buffer(source.tile_positions().count())?;
    positions.extend(source.tile_positions());
    positions.sort_unstable_by_key(|&(x, y)| (y, x));
    Ok((positions, reservation))
}

fn canvas_positions(source: &PixelStore) -> impl Iterator<Item = (u32, u32)> {
    let columns = source.width().div_ceil(TILE_SIZE);
    (0..source.height().div_ceil(TILE_SIZE)).flat_map(move |y| (0..columns).map(move |x| (x, y)))
}

/// Returns the row-major tile positions visited by a whole-layer render.
/// The construction budget is released on return.
pub fn effect_tile_positions(
    effect: &dyn Effect,
    params: &Params,
    source: &PixelStore,
) -> Result<Vec<(u32, u32)>, EffectError> {
    check_values(effect.schema(), &params.0)?;
    if effect.halo(params) == 0 {
        return Ok(allocated_positions(source)?.0);
    }
    let count = (source.width().div_ceil(TILE_SIZE) as usize)
        .checked_mul(source.height().div_ceil(TILE_SIZE) as usize)
        .ok_or(EffectError::MemoryLimit)?;
    let (mut positions, _reservation) = position_buffer(count)?;
    positions.extend(canvas_positions(source));
    Ok(positions)
}

/// Renders a new layer, validating even parameters built for another schema.
pub fn render_layer(
    effect: &dyn Effect,
    params: &Params,
    source: &PixelStore,
) -> Result<PixelStore, EffectError> {
    render_tiles(effect, params, source, None)
}

/// Building block for effect renderers.
/// Renders the supplied in-canvas tiles in order, or the whole layer for `None`.
/// Sampling always reads the full source, including neighbors outside the output.
pub fn render_tiles(
    effect: &dyn Effect,
    params: &Params,
    source: &PixelStore,
    positions: Option<&[(u32, u32)]>,
) -> Result<PixelStore, EffectError> {
    check_values(effect.schema(), &params.0)?;
    if positions == Some(&[]) {
        return Ok(PixelStore::new(
            source.width(),
            source.height(),
            source.background(),
        ));
    }
    let (width, height) = (source.width(), source.height());
    let halo = effect.halo(params);
    let mut tile = TileBuf::new()?;
    let mut background = source.background();
    if halo == 0 {
        // A single sample represents every unallocated pixel.
        let sample = PixelStore::new(1, 1, background);
        tile.render(effect, params, &sample, halo, (0, 0))?;
        if let Some(&color) = tile.pixels.first() {
            background = color;
        }
    }
    let mut output = PixelStore::new(width, height, background);
    let mut render = |position| -> Result<(), EffectError> {
        tile.render(effect, params, source, halo, position)?;
        for (x, y, &mut color) in tile.pixels_mut() {
            if color != background {
                output.set(x, y, color)?;
            }
        }
        Ok(())
    };
    if let Some(positions) = positions {
        for &position in positions {
            if halo != 0 || source.tile_id(position.0, position.1).is_some() {
                render(position)?;
            }
        }
    } else if halo == 0 {
        let (positions, _reservation) = allocated_positions(source)?;
        for position in positions {
            render(position)?;
        }
    } else {
        for position in canvas_positions(source) {
            render(position)?;
        }
    }
    Ok(output)
}
