use super::{FileError, MIB, dimensions, reserve};
use hoshi_controller::convert;
use hoshi_core::{
    Color, CompositeSampler, Document, MAX_DIMENSION, PixelStore, memory_budget, memory_usage,
};
use image::ImageDecoder;
use std::{
    fs::File,
    io::{BufReader, Read, Seek, SeekFrom},
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
};

// Snapshot the regular file's length so codecs that internally read_to_end
// cannot outgrow their reservation if another process appends while importing.
struct InputFile<'a> {
    cancel: &'a AtomicBool,
    file: File,
    length: u64,
    position: u64,
}
fn check_cancelled(cancel: &AtomicBool) -> std::io::Result<()> {
    if cancel.load(Ordering::Relaxed) {
        // Interrupted would cause read_exact to retry forever.
        return Err(std::io::Error::other("open cancelled"));
    }
    Ok(())
}

impl Read for InputFile<'_> {
    fn read(&mut self, output: &mut [u8]) -> std::io::Result<usize> {
        check_cancelled(self.cancel)?;
        let remaining = self.length.saturating_sub(self.position);
        let count = usize::try_from(remaining)
            .unwrap_or(usize::MAX)
            .min(output.len());
        let read = self.file.read(&mut output[..count])?;
        self.position += u64::try_from(read).map_err(std::io::Error::other)?;
        Ok(read)
    }
}
impl Seek for InputFile<'_> {
    fn seek(&mut self, from: SeekFrom) -> std::io::Result<u64> {
        let target = match from {
            SeekFrom::Start(n) => i128::from(n),
            SeekFrom::Current(n) => i128::from(self.position) + i128::from(n),
            SeekFrom::End(n) => i128::from(self.length) + i128::from(n),
        };
        let target = u64::try_from(target).map_err(|_| {
            std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "image file offset out of range",
            )
        })?;
        self.position = self.file.seek(SeekFrom::Start(target))?;
        Ok(self.position)
    }
}
/// Opens a project or a flat image. A flat image becomes one layer named
/// `layer_name`, the default background name in the user's language.
pub fn load(path: &Path, layer_name: &str) -> Result<Document, FileError> {
    load_cancellable(path, layer_name, &AtomicBool::new(false))
}

/// Stops reading the file once cancellation is requested.
pub(crate) fn load_cancellable(
    path: &Path,
    layer_name: &str,
    cancel: &AtomicBool,
) -> Result<Document, FileError> {
    // Opening a FIFO can block before we can inspect the file handle.
    if !std::fs::metadata(path)?.is_file() {
        return Err(FileError::NotARegularFile);
    }
    let file = File::open(path)?;
    let metadata = file.metadata()?;
    if !metadata.is_file() {
        return Err(FileError::NotARegularFile);
    }
    let mut file = InputFile {
        file,
        cancel,
        length: metadata.len(),
        position: 0,
    };
    let mut prefix = [0; 65536];
    let count = file.read(&mut prefix)?;
    file.seek(SeekFrom::Start(0))?;
    let prefix = &prefix[..count];
    if prefix.starts_with(b"HOSHIPNT")
        || path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("hoshi"))
    {
        return Document::read_project(BufReader::new(file)).map_err(FileError::InvalidProject);
    }
    if path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("pdn"))
    {
        return Err(FileError::PdnImportUnsupported);
    }
    let format = image::guess_format(prefix).or_else(|_| image::ImageFormat::from_path(path))?;
    if format == image::ImageFormat::Png {
        return decode_png(BufReader::new(file), layer_name);
    }
    let resolution = jpeg_density(prefix).unwrap_or(96.);
    // image's JPEG decoder and ICO's embedded-image path retain encoded input.
    // Charge that format-specific working set rather than imposing a disk-size cap.
    let encoded_bytes = if matches!(format, image::ImageFormat::Jpeg | image::ImageFormat::Ico) {
        file.length.checked_mul(3).ok_or(FileError::MemoryLimit)?
    } else {
        0
    };
    let _encoded = reserve(encoded_bytes)?;
    let header_bytes = (memory_budget().saturating_sub(memory_usage()) / 4).min(32 * MIB);
    let _header = reserve(header_bytes)?;
    let mut reader = image::ImageReader::with_format(BufReader::new(file), format);
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(header_bytes);
    limits.max_image_width = Some(MAX_DIMENSION);
    limits.max_image_height = Some(MAX_DIMENSION);
    reader.limits(limits);
    let mut decoder = reader.into_decoder()?;
    let (width, height) = decoder.dimensions();
    dimensions(width, height)?;
    if !matches!(
        decoder.color_type(),
        image::ColorType::L8
            | image::ColorType::La8
            | image::ColorType::Rgb8
            | image::ColorType::Rgba8
    ) {
        return Err(FileError::UnsupportedChannelDepth);
    }
    let scratch_bytes = u64::from(width) * u64::from(height) * 8;
    let _scratch = reserve(scratch_bytes)?;
    let mut frame_limits = image::Limits::default();
    frame_limits.max_alloc = Some(scratch_bytes + header_bytes);
    frame_limits.max_image_width = Some(MAX_DIMENSION);
    frame_limits.max_image_height = Some(MAX_DIMENSION);
    decoder.set_limits(frame_limits)?;
    if decoder
        .icc_profile()?
        .is_some_and(|p| !p.is_empty() && !super::icc::is_srgb_equivalent(&p))
    {
        return Err(FileError::UnsupportedIccProfile);
    }
    let orientation = decoder.orientation()?;
    let mut picture = image::DynamicImage::from_decoder(decoder)?;
    // The consumed decoder has released its encoded bytes and metadata now.
    drop(_encoded);
    drop(_header);
    picture.apply_orientation(orientation);
    let rgba = picture.into_rgba8();
    let (width, height) = rgba.dimensions();
    let mut background = Color::TRANSPARENT;
    let mut balance = 0;
    for row in rgba.rows() {
        check_cancelled(cancel)?;
        for p in row {
            background_vote(
                &mut background,
                &mut balance,
                Color::rgba(p[0], p[1], p[2], p[3]),
            );
        }
    }
    let mut pixels = PixelStore::new(width, height, background);
    for (_, row) in rgba.enumerate_rows() {
        check_cancelled(cancel)?;
        for (x, y, p) in row {
            pixels
                .set(x, y, Color::rgba(p[0], p[1], p[2], p[3]))
                .map_err(|_| FileError::MemoryLimit)?;
        }
    }
    Document::from_pixels(width, height, resolution, pixels)
        .map(|document| document.with_layer_name(layer_name))
        .map_err(FileError::InvalidImage)
}
fn decode_png(input: BufReader<InputFile>, layer_name: &str) -> Result<Document, FileError> {
    // png's metadata and decoder workspace are bounded independently of the
    // encoded file's length. Pixel rows are moved directly into sparse storage.
    let decoder_bytes = (memory_budget().saturating_sub(memory_usage()) / 2).min(32 * MIB);
    let _decoder_memory = reserve(decoder_bytes)?;
    let mut decoder = png::Decoder::new(input);
    decoder.set_limits(png::Limits {
        bytes: usize::try_from(decoder_bytes).map_err(|_| FileError::MemoryLimit)?,
    });
    decoder.set_transformations(png::Transformations::EXPAND);
    let mut reader = decoder.read_info()?;
    let info = reader.info();
    if info
        .icc_profile
        .as_deref()
        .is_some_and(|p| !p.is_empty() && !super::icc::is_srgb_equivalent(p))
    {
        return Err(FileError::UnsupportedPngIccProfile);
    }
    let (width, height) = info
        .frame_control
        .map_or((info.width, info.height), |f| (f.width, f.height));
    dimensions(width, height)?;
    if info.bit_depth == png::BitDepth::Sixteen {
        return Err(FileError::Unsupported16Bit);
    }
    let mut resolution = info
        .pixel_dims
        .filter(|p| p.unit == png::Unit::Meter && p.xppu > 0)
        .map(|p| f64::from(p.xppu) * 0.0254)
        .unwrap_or(96.);
    if let Some(exact) = info
        .uncompressed_latin1_text
        .iter()
        .find(|t| t.keyword == "HoshiPaint.Resolution")
        .and_then(|t| t.text.parse::<f64>().ok())
        .filter(|r| Document::validate_resolution(*r).is_ok())
    {
        resolution = exact;
    }
    if Document::validate_resolution(resolution).is_err() {
        resolution = 96.;
    }
    let interlaced = info.interlaced;
    let (color_type, depth) = reader.output_color_type();
    if depth != png::BitDepth::Eight {
        return Err(FileError::UnsupportedPngDepth);
    }
    let channels = color_type.samples();
    let _rows = reserve(u64::from(width) * 4 * 8 + MIB)?;
    let passes: &[(u32, u32, u32, u32)] = if interlaced {
        &[
            (0, 0, 8, 8),
            (4, 0, 8, 8),
            (0, 4, 4, 8),
            (2, 0, 4, 4),
            (0, 2, 2, 4),
            (1, 0, 2, 2),
            (0, 1, 1, 2),
        ]
    } else {
        &[(0, 0, 1, 1)]
    };
    let mut pixels = None;
    let mut pending: Vec<(u32, u32, u32, Vec<u8>)> = Vec::with_capacity(4);
    let mut background = Color::TRANSPARENT;
    let mut balance = 0;
    for &(x0, y0, dx, dy) in passes {
        if x0 >= width || y0 >= height {
            continue;
        }
        for y in (y0..height).step_by(convert::pixel_index(dy).map_err(FileError::InvalidPng)?) {
            let row = reader.next_row()?.ok_or(FileError::TruncatedPngRows)?;
            let expected = convert::pixel_index((width - x0).div_ceil(dx))
                .map_err(FileError::InvalidPng)?
                * channels;
            if row.data().len() != expected {
                return Err(FileError::InvalidPngRowDimensions);
            }
            if let Some(pixels) = pixels.as_mut() {
                store_png_row(pixels, row.data(), x0, y, dx, color_type)?;
            } else {
                for p in row.data().chunks_exact(channels) {
                    background_vote(&mut background, &mut balance, png_color(color_type, p)?);
                }
                let mut buffered = Vec::new();
                buffered
                    .try_reserve_exact(row.data().len())
                    .map_err(|_| FileError::MemoryLimit)?;
                buffered.extend_from_slice(row.data());
                pending.push((x0, y, dx, buffered));
                if pending.len() == 4 {
                    let mut initialized = PixelStore::new(width, height, background);
                    for (x0, y, dx, row) in pending.drain(..) {
                        store_png_row(&mut initialized, &row, x0, y, dx, color_type)?;
                    }
                    pixels = Some(initialized);
                }
            }
        }
    }
    if pixels.is_none() && !pending.is_empty() {
        let mut initialized = PixelStore::new(width, height, background);
        for (x0, y, dx, row) in pending.drain(..) {
            store_png_row(&mut initialized, &row, x0, y, dx, color_type)?;
        }
        pixels = Some(initialized);
    }
    reader.finish()?;
    Document::from_pixels(
        width,
        height,
        resolution,
        pixels.ok_or(FileError::MissingPngPixels)?,
    )
    .map(|document| document.with_layer_name(layer_name))
    .map_err(FileError::InvalidPng)
}
fn background_vote(candidate: &mut Color, balance: &mut usize, color: Color) {
    if *balance == 0 {
        *candidate = color;
        *balance = 1;
    } else if *candidate == color {
        *balance += 1;
    } else {
        *balance -= 1;
        if *balance == 0 {
            *candidate = color;
        }
    }
}
fn png_color(kind: png::ColorType, p: &[u8]) -> Result<Color, FileError> {
    Ok(match kind {
        png::ColorType::Rgba => Color::rgba(p[0], p[1], p[2], p[3]),
        png::ColorType::Rgb => Color::rgba(p[0], p[1], p[2], 255),
        png::ColorType::GrayscaleAlpha => Color::rgba(p[0], p[0], p[0], p[1]),
        png::ColorType::Grayscale => Color::rgba(p[0], p[0], p[0], 255),
        _ => return Err(FileError::UnsupportedPngColorType),
    })
}
fn store_png_row(
    pixels: &mut PixelStore,
    row: &[u8],
    x0: u32,
    y: u32,
    dx: u32,
    kind: png::ColorType,
) -> Result<(), FileError> {
    for (index, p) in row.chunks_exact(kind.samples()).enumerate() {
        pixels
            .set(
                x0 + convert::coordinate_u32(index) * dx,
                y,
                png_color(kind, p)?,
            )
            .map_err(|_| FileError::MemoryLimit)?;
    }
    Ok(())
}

fn jpeg_density(bytes: &[u8]) -> Option<f64> {
    if !bytes.starts_with(&[255, 216]) {
        return None;
    }
    let mut i = 2;
    while i + 4 <= bytes.len() {
        if bytes[i] != 255 {
            return None;
        }
        let marker = bytes[i + 1];
        i += 2;
        if matches!(marker, 0xda | 0xd9) {
            break;
        }
        let length = usize::from(u16::from_be_bytes([*bytes.get(i)?, *bytes.get(i + 1)?]));
        if length < 2 {
            return None;
        }
        let data = bytes.get(i + 2..i + length)?;
        if marker == 0xe0 && data.starts_with(b"JFIF\0") && data.len() >= 12 {
            let value = f64::from(u16::from_be_bytes([data[8], data[9]]));
            let value = match data[7] {
                1 => value,
                2 => value * 2.54,
                _ => return None,
            };
            return Document::validate_resolution(value).ok().map(|_| value);
        }
        i += length;
    }
    None
}
pub(super) struct JpegView<'a> {
    pub(super) sampler: CompositeSampler<'a>,
    pub(super) width: u32,
    pub(super) height: u32,
}
impl image::GenericImageView for JpegView<'_> {
    type Pixel = image::Rgb<u8>;
    fn dimensions(&self) -> (u32, u32) {
        (self.width, self.height)
    }
    fn get_pixel(&self, x: u32, y: u32) -> Self::Pixel {
        let c = self.sampler.pixel(x, y);
        image::Rgb([c.r, c.g, c.b])
    }
}

#[cfg(all(test, unix))]
#[test]
fn rejects_fifo_without_waiting_for_a_writer() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("input.png");
    assert!(
        std::process::Command::new("mkfifo")
            .arg(&path)
            .status()
            .unwrap()
            .success()
    );
    let (sender, receiver) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = sender.send(load(&path, "layer"));
    });
    assert!(matches!(
        receiver.recv_timeout(std::time::Duration::from_secs(5)),
        Ok(Err(FileError::NotARegularFile))
    ));
}
