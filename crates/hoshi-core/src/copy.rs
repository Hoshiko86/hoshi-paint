use crate::{Color, Document, Error, PixelStore, convert::channel_u8};

/// Determines which committed pixels are copied.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CopySource {
    /// The active layer before opacity and blending.
    Layer,
    /// The composite of all visible layers.
    Flattened,
}

impl Document {
    /// Copies the selection bounds or the entire canvas without changing history.
    /// Antialiased selection coverage scales alpha and preserves straight RGB.
    pub fn copy_pixels(&self, source: CopySource) -> Result<PixelStore, Error> {
        let (left, top, right, bottom) =
            self.selection_bounds()
                .unwrap_or((0, 0, self.width(), self.height()));
        let mask = self.build_preview_clip()?;
        let layer = self
            .layers()
            .get(self.selected_layer())
            .ok_or(Error::InvalidLayer)?;
        let floating = self
            .state
            .floating
            .as_ref()
            .filter(|f| f.layer == self.selected_layer());
        let sampler = self.sampler(false);
        let mut pixels = PixelStore::new(right - left, bottom - top, Color::TRANSPARENT);
        for y in top..bottom {
            for x in left..right {
                let mut color = match source {
                    CopySource::Layer => {
                        let stored = layer.pixels().get(x, y);
                        floating.map_or(stored, |f| f.pixel(stored, x, y, self.pixel_resampling))
                    }
                    CopySource::Flattened => sampler.pixel(x, y),
                };
                if let Some(mask) = &mask {
                    let alpha = u16::from(color.a) * u16::from(mask.get(x, y));
                    color.a = channel_u8((alpha + 127) / 255);
                }
                pixels.set(x - left, y - top, color)?;
            }
        }
        Ok(pixels)
    }
}
