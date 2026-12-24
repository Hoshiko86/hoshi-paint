//! Image-first clipboard access for desktop commands.

use arboard::ImageData;
use hoshi_core::{Color, Document, MemoryReservation};
use thiserror::Error;

/// Reads prefer images. Text can serve as a fallback on image writes.
pub trait Clipboard {
    /// Returns the preferred supported content without changing it.
    fn read(&mut self) -> Result<ClipContent, ClipboardError>;
    /// Replaces clipboard content with plain text.
    fn write_text(&mut self, text: &str) -> Result<(), ClipboardError>;
    /// Writes an image, optionally falling back to text if the format is unsupported.
    fn write_image(&mut self, image: &ClipImage, text: Option<&str>) -> Result<(), ClipboardError>;
}

/// The preferred supported format, or empty when neither is available.
#[derive(Debug)]
pub enum ClipContent {
    Image(ClipImage),
    Text(String),
    Empty,
}

/// Row-major straight RGBA8 pixels charged to the shared budget for their lifetime.
#[derive(Debug)]
pub struct ClipImage {
    width: u32,
    height: u32,
    pixels: Vec<Color>,
    _reservation: MemoryReservation,
}

impl ClipImage {
    /// Reserve before consuming the pixel source, which must fill the image exactly.
    pub fn new(
        width: u32,
        height: u32,
        mut pixels: impl Iterator<Item = Color>,
    ) -> Result<Self, ClipboardError> {
        Document::validate_image_size(width, height).map_err(|_| ClipboardError::InvalidImage)?;
        let count = width as usize * height as usize;
        let reservation = reserve_pixels(count)?;
        let mut buffer = Vec::new();
        buffer
            .try_reserve_exact(count)
            .map_err(|_| ClipboardError::MemoryLimit)?;
        buffer.extend(pixels.by_ref().take(count));
        if buffer.len() != count || pixels.next().is_some() {
            return Err(ClipboardError::InvalidImage);
        }
        Ok(Self {
            width,
            height,
            pixels: buffer,
            _reservation: reservation,
        })
    }

    /// Returns the width, height and row-major pixels of this image.
    pub fn parts(&self) -> (u32, u32, &[Color]) {
        (self.width, self.height, &self.pixels)
    }

    fn from_rgba(data: ImageData<'_>) -> Result<Self, ClipboardError> {
        let width = u32::try_from(data.width).map_err(|_| ClipboardError::InvalidImage)?;
        let height = u32::try_from(data.height).map_err(|_| ClipboardError::InvalidImage)?;
        let (pixels, remainder) = data.bytes.as_chunks::<4>();
        if !remainder.is_empty() {
            return Err(ClipboardError::InvalidImage);
        }
        Self::new(
            width,
            height,
            pixels.iter().map(|&[r, g, b, a]| Color::rgba(r, g, b, a)),
        )
    }
}

fn reserve_pixels(count: usize) -> Result<MemoryReservation, ClipboardError> {
    MemoryReservation::new(count as u64 * 4).map_err(|_| ClipboardError::MemoryLimit)
}

/// Typed failures for the command layer to localize.
#[derive(Debug, Error)]
pub enum ClipboardError {
    #[error("clipboard unavailable")]
    Unavailable,
    #[error("clipboard memory limit")]
    MemoryLimit,
    #[error("invalid clipboard image")]
    InvalidImage,
    #[error("clipboard platform error")]
    Platform(#[from] arboard::Error),
}

/// Opens on first use and retains ownership between operations.
#[derive(Default)]
pub(crate) struct SystemClipboard(Option<arboard::Clipboard>);

impl SystemClipboard {
    fn open(&mut self) -> Result<&mut arboard::Clipboard, ClipboardError> {
        if self.0.is_none() {
            self.0 = Some(arboard::Clipboard::new().map_err(|_| ClipboardError::Unavailable)?);
        }
        self.0.as_mut().ok_or(ClipboardError::Unavailable)
    }
}

impl Clipboard for SystemClipboard {
    fn read(&mut self) -> Result<ClipContent, ClipboardError> {
        let clipboard = self.open()?;
        // arboard exposes dimensions only with the decoded RGBA buffer.
        match clipboard.get_image() {
            Ok(data) => {
                let _scratch = reserve_pixels(data.bytes.len() / 4)?;
                return ClipImage::from_rgba(data).map(ClipContent::Image);
            }
            Err(arboard::Error::ContentNotAvailable) => {}
            Err(arboard::Error::ConversionFailure) => return Err(ClipboardError::InvalidImage),
            Err(error) => return Err(error.into()),
        }
        match clipboard.get_text() {
            Ok(text) => Ok(ClipContent::Text(text)),
            Err(arboard::Error::ContentNotAvailable) => Ok(ClipContent::Empty),
            Err(error) => Err(error.into()),
        }
    }

    fn write_text(&mut self, text: &str) -> Result<(), ClipboardError> {
        self.open()?.set_text(text).map_err(Into::into)
    }

    fn write_image(&mut self, image: &ClipImage, text: Option<&str>) -> Result<(), ClipboardError> {
        let clipboard = self.open()?;
        let _scratch = reserve_pixels(image.pixels.len())?;
        let mut bytes = Vec::new();
        bytes
            .try_reserve_exact(image.pixels.len() * 4)
            .map_err(|_| ClipboardError::MemoryLimit)?;
        for color in &image.pixels {
            bytes.extend_from_slice(&[color.r, color.g, color.b, color.a]);
        }
        let result = clipboard.set_image(ImageData {
            width: image.width as usize,
            height: image.height as usize,
            bytes: bytes.into(),
        });
        // arboard setters replace the clipboard. Never overwrite a successful image.
        match (result, text) {
            (
                Err(arboard::Error::ConversionFailure | arboard::Error::ContentNotAvailable),
                Some(text),
            ) => clipboard.set_text(text).map_err(Into::into),
            (result, _) => result.map_err(Into::into),
        }
    }
}

/// In-memory clipboard with independently available image and text formats.
#[cfg(test)]
#[derive(Default)]
pub(crate) struct FakeClipboard {
    image: Option<ClipImage>,
    text: Option<String>,
}

#[cfg(test)]
impl FakeClipboard {
    fn copy_image(image: &ClipImage) -> Result<ClipImage, ClipboardError> {
        ClipImage::new(image.width, image.height, image.pixels.iter().copied())
    }
}

#[cfg(test)]
impl Clipboard for FakeClipboard {
    fn read(&mut self) -> Result<ClipContent, ClipboardError> {
        if let Some(image) = &self.image {
            return Self::copy_image(image).map(ClipContent::Image);
        }
        // Each read returns owned content and leaves the clipboard intact.
        Ok(self
            .text
            .clone()
            .map_or(ClipContent::Empty, ClipContent::Text))
    }

    fn write_text(&mut self, text: &str) -> Result<(), ClipboardError> {
        self.text = Some(text.to_owned());
        self.image = None;
        Ok(())
    }

    fn write_image(&mut self, image: &ClipImage, text: Option<&str>) -> Result<(), ClipboardError> {
        self.image = Some(Self::copy_image(image)?);
        self.text = text.map(str::to_owned);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hoshi_core::MAX_DIMENSION;

    #[test]
    fn rejects_invalid_dimensions_and_pixel_counts() {
        for (width, height) in [
            (0, 1),
            (1, 0),
            (MAX_DIMENSION + 1, 1),
            (1, MAX_DIMENSION + 1),
            (1, 2),
            (2, 1),
        ] {
            assert!(matches!(
                ClipImage::new(width, height, std::iter::once(Color::TRANSPARENT)),
                Err(ClipboardError::InvalidImage)
            ));
        }
        assert!(matches!(
            ClipImage::new(1, 1, [Color::TRANSPARENT; 2].into_iter()),
            Err(ClipboardError::InvalidImage)
        ));
    }

    #[test]
    fn budget_precedes_pixel_allocation_and_conversion() {
        // Use the largest valid image without changing the process-wide budget.
        let width = MAX_DIMENSION as usize;
        let height = width.min(usize::MAX / 4 / width);
        let pixels = (0..width * height).map(|_| panic!("unexpected pixel conversion"));
        assert!(matches!(
            ClipImage::new(MAX_DIMENSION, height as u32, pixels),
            Err(ClipboardError::MemoryLimit)
        ));
    }

    #[test]
    fn rejects_partial_rgba_pixel() {
        let data = ImageData {
            width: 1,
            height: 1,
            bytes: vec![0; 5].into(),
        };
        assert!(matches!(
            ClipImage::from_rgba(data),
            Err(ClipboardError::InvalidImage)
        ));
    }

    #[test]
    fn fake_round_trips_image_and_text_and_prefers_image() {
        let mut clipboard = FakeClipboard::default();
        assert!(matches!(clipboard.read().unwrap(), ClipContent::Empty));
        let image = ClipImage::from_rgba(ImageData {
            width: 2,
            height: 1,
            bytes: vec![1, 2, 3, 4, 5, 6, 7, 0].into(),
        })
        .unwrap();
        clipboard.write_image(&image, Some("sample")).unwrap();
        drop(image);
        let ClipContent::Image(read) = clipboard.read().unwrap() else {
            panic!()
        };
        assert_eq!((read.width, read.height), (2, 1));
        assert_eq!(
            read.pixels,
            [Color::rgba(1, 2, 3, 4), Color::rgba(5, 6, 7, 0)]
        );
        clipboard.write_text("replacement").unwrap();
        assert!(
            matches!(clipboard.read().unwrap(), ClipContent::Text(text) if text == "replacement")
        );
        clipboard.write_image(&read, Some("sample")).unwrap();
        clipboard.image = None;
        assert!(matches!(clipboard.read().unwrap(), ClipContent::Text(text) if text == "sample"));
    }
}
