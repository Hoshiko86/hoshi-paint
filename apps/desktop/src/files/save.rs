use super::{FileError, FileFormat, MIB, decode::JpegView, reserve};
use hoshi_controller::convert;
use hoshi_core::Document;
#[cfg(unix)]
use std::fs::File;
use std::{
    fs,
    io::{BufWriter, Seek, Write},
    path::Path,
};

fn write_rgba(
    output: &mut (impl Write + Seek),
    document: &Document,
    format: image::ImageFormat,
) -> Result<(), FileError> {
    let (width, height) = (document.width(), document.height());
    let bytes = u64::from(width) * u64::from(height) * 4;
    // TGA swaps channels in a copy. Lossless WebP also buffers the encoded frame.
    let scratch = match format {
        image::ImageFormat::Tga => bytes,
        image::ImageFormat::WebP => 3 * bytes + MIB,
        _ => MIB,
    };
    let _reservation = reserve(bytes + scratch)?;
    let mut rgba = Vec::new();
    rgba.try_reserve_exact(usize::try_from(bytes).map_err(|_| FileError::MemoryLimit)?)
        .map_err(|_| FileError::MemoryLimit)?;
    // Like PNG, preserve RGB under zero alpha on an already flat layer.
    let direct = match document.layers() {
        [layer] if layer.visible() && layer.opacity() == 255 && !document.has_floating() => {
            Some(layer.pixels())
        }
        _ => None,
    };
    let sampler = document.sampler(false);
    for y in 0..height {
        for x in 0..width {
            let c = direct.map_or_else(|| sampler.pixel(x, y), |pixels| pixels.get(x, y));
            rgba.extend_from_slice(&[c.r, c.g, c.b, c.a]);
        }
    }
    image::write_buffer_with_format(
        output,
        &rgba,
        width,
        height,
        image::ColorType::Rgba8,
        format,
    )?;
    Ok(())
}

pub fn save_atomic(
    path: &Path,
    document: &Document,
    format: FileFormat,
    jpeg_quality: u8,
) -> Result<(), FileError> {
    if document.has_effect_preview() {
        return Err(FileError::InvalidImage(hoshi_core::Error::ActiveEffect));
    }
    if document.active_shape().is_some()
        || document.active_line().is_some()
        || document.active_gradient().is_some()
    {
        return Err(FileError::ActiveShape);
    }
    format.check_rgba_size(document.width(), document.height())?;
    if format == FileFormat::Jpeg {
        if document.resolution().round() > 65535. {
            return Err(FileError::JpegDensityTooHigh);
        }
        if document.width() > 65535 || document.height() > 65535 {
            return Err(FileError::JpegDimensionsTooLarge);
        }
        if document.has_transparency() {
            return Err(FileError::JpegTransparency);
        }
    }
    let parent = path.parent().ok_or(FileError::MissingSaveParent)?;
    let permissions = match fs::metadata(path) {
        Ok(meta) => {
            if meta.permissions().readonly() {
                return Err(FileError::ReadOnlyDestination);
            }
            Some(meta.permissions())
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(e.into()),
    };
    let mut temporary = tempfile::NamedTempFile::new_in(parent)?;
    {
        let mut output = BufWriter::new(temporary.as_file_mut());
        match format {
            FileFormat::Project => document.write_project(&mut output)?,
            FileFormat::Bmp => write_rgba(&mut output, document, image::ImageFormat::Bmp)?,
            FileFormat::Tga => write_rgba(&mut output, document, image::ImageFormat::Tga)?,
            FileFormat::Tiff => write_rgba(&mut output, document, image::ImageFormat::Tiff)?,
            FileFormat::WebP => write_rgba(&mut output, document, image::ImageFormat::WebP)?,
            FileFormat::Png => {
                let _scratch = reserve(u64::from(document.width()) * 4 * 8 + MIB)?;
                let mut encoder =
                    png::Encoder::new(&mut output, document.width(), document.height());
                encoder.set_color(png::ColorType::Rgba);
                encoder.set_depth(png::BitDepth::Eight);
                let density = convert::saturating_u32((document.resolution() / 0.0254).round());
                encoder.set_pixel_dims(Some(png::PixelDimensions {
                    xppu: density,
                    yppu: density,
                    unit: png::Unit::Meter,
                }));
                encoder.add_text_chunk(
                    "HoshiPaint.Resolution".into(),
                    document.resolution().to_string(),
                )?;
                let mut writer = encoder.write_header()?;
                let mut row = Vec::new();
                let row_bytes =
                    convert::pixel_index(document.width()).map_err(FileError::InvalidImage)? * 4;
                row.try_reserve_exact(row_bytes)
                    .map_err(|_| FileError::MemoryLimit)?;
                row.resize(row_bytes, 0);
                let direct = document.layers().len() == 1
                    && !document.has_floating()
                    && document.layers()[0].visible()
                    && document.layers()[0].opacity() == 255;
                let sampler = document.sampler(false);
                {
                    let mut stream = writer.stream_writer()?;
                    for y in 0..document.height() {
                        for (x, pixel) in (0..document.width()).zip(row.as_chunks_mut::<4>().0) {
                            let c = if direct {
                                document.layers()[0].pixels().get(x, y)
                            } else {
                                sampler.pixel(x, y)
                            };
                            *pixel = [c.r, c.g, c.b, c.a];
                        }
                        stream.write_all(&row)?;
                    }
                    stream.finish()?;
                }
                writer.finish()?;
            }
            FileFormat::Jpeg => {
                let _scratch = reserve(4 * MIB)?;
                let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(
                    &mut output,
                    jpeg_quality.clamp(1, 100),
                );
                encoder.set_pixel_density(image::codecs::jpeg::PixelDensity::dpi(
                    u16::try_from(convert::saturating_u32(document.resolution().round()))
                        .unwrap_or(u16::MAX),
                ));
                encoder.encode_image(&JpegView {
                    sampler: document.sampler(false),
                    width: document.width(),
                    height: document.height(),
                })?;
            }
        }
        output.flush()?;
    }
    temporary.flush()?;
    if let Some(p) = permissions {
        temporary.as_file().set_permissions(p)?;
    }
    temporary.as_file().sync_all()?;
    temporary.persist(path).map_err(|e| e.error)?;
    sync_parent(parent)?;
    Ok(())
}

/// Makes the rename durable: on Unix the parent folder's entry is fsynced.
/// Windows has no std folder handle; NTFS journals the rename itself.
#[cfg(unix)]
pub(super) fn sync_parent(parent: &Path) -> Result<(), FileError> {
    let parent = if parent.as_os_str().is_empty() {
        Path::new(".")
    } else {
        parent
    };
    File::open(parent)?.sync_all()?;
    Ok(())
}
#[cfg(not(unix))]
pub(super) fn sync_parent(_: &Path) -> Result<(), FileError> {
    Ok(())
}
