use std::{num::NonZeroUsize, thread};

use hoshi_core::effects::{Effect, EffectError, Params};
use hoshi_core::{
    EffectRenderer, MemoryReservation, PixelStore, effect_tile_positions, render_tiles,
};

/// Renders contiguous ranges of tiles on at most sixteen scoped workers.
pub struct ParallelRenderer {
    threads: NonZeroUsize,
}

impl Default for ParallelRenderer {
    fn default() -> Self {
        Self::new(thread::available_parallelism().unwrap_or(NonZeroUsize::MIN))
    }
}

impl ParallelRenderer {
    /// Limits workers to the requested parallelism or sixteen, whichever is smaller.
    pub fn new(threads: NonZeroUsize) -> Self {
        Self {
            threads: threads.min(NonZeroUsize::new(16).unwrap_or(NonZeroUsize::MIN)),
        }
    }
}

impl EffectRenderer for ParallelRenderer {
    fn render(
        &self,
        effect: &dyn Effect,
        params: &Params,
        source: &PixelStore,
        positions: Option<&[(u32, u32)]>,
    ) -> Result<PixelStore, EffectError> {
        if self.threads.get() == 1 {
            return render_tiles(effect, params, source, positions);
        }
        let all;
        let _reservation;
        let tiles = if let Some(tiles) = positions {
            tiles
        } else {
            all = effect_tile_positions(effect, params, source)?;
            // Keep the returned list charged while workers borrow it.
            _reservation = MemoryReservation::new(size_of_val(all.as_slice()) as u64)
                .map_err(|_| EffectError::MemoryLimit)?;
            &all
        };
        if tiles.is_empty() {
            // A uniform whole layer still needs its implicit background transformed.
            return render_tiles(effect, params, source, positions);
        }

        if tiles.len() == 1 {
            return render_tiles(effect, params, source, Some(tiles));
        }

        let workers = self.threads.get().min(tiles.len());
        let mut parts: Vec<_> = (0..workers)
            .map(|_| Err(EffectError::MemoryLimit))
            .collect();
        thread::scope(|scope| {
            let mut remaining = tiles;
            for (index, part) in parts.iter_mut().enumerate() {
                let len = tiles.len() / workers + usize::from(index < tiles.len() % workers);
                let (chunk, rest) = remaining.split_at(len);
                remaining = rest;
                // A failed spawn leaves the resource error in its ordered slot.
                if thread::Builder::new()
                    .spawn_scoped(scope, move || {
                        *part = render_tiles(effect, params, source, Some(chunk));
                    })
                    .is_err()
                {
                    break;
                }
            }
        });

        let mut parts = parts.into_iter();
        let mut output = parts.next().ok_or(EffectError::MemoryLimit)??;
        for part in parts {
            output.absorb(part?)?;
        }
        Ok(output)
    }
}
