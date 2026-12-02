use std::io::Cursor;

use fast_image_resize::images::Image as FirImage;
use fast_image_resize::{FilterType, PixelType, ResizeAlg, ResizeOptions, Resizer};
use image::{DynamicImage, ImageReader};
use pyo3::exceptions::{PyRuntimeError, PyValueError};
use pyo3::prelude::*;

fn resize_dimensions(width: u32, height: u32, max_edge: u32) -> (u32, u32) {
    let longest = width.max(height);
    if max_edge == 0 || longest <= max_edge {
        return (width, height);
    }
    let scale = f64::from(max_edge) / f64::from(longest);
    let new_w = ((f64::from(width) * scale).round() as u32).max(1);
    let new_h = ((f64::from(height) * scale).round() as u32).max(1);
    (new_w, new_h)
}

fn resize_to_edge(
    img: &DynamicImage,
    max_edge: u32,
    has_alpha: bool,
) -> Result<DynamicImage, String> {
    let (w, h) = (img.width(), img.height());
    let (dst_w, dst_h) = resize_dimensions(w, h, max_edge);
    if dst_w == w && dst_h == h {
        return Ok(if has_alpha {
            DynamicImage::ImageRgba8(img.to_rgba8())
        } else {
            DynamicImage::ImageRgb8(img.to_rgb8())
        });
    }

    let pixel_type = if has_alpha {
        PixelType::U8x4
    } else {
        PixelType::U8x3
    };
    let src_bytes = if has_alpha {
        img.to_rgba8().into_raw()
    } else {
        img.to_rgb8().into_raw()
    };

    let src_image = FirImage::from_vec_u8(w, h, src_bytes, pixel_type)
        .map_err(|e| format!("INVALID_IMAGE: {e}"))?;
    let mut dst_image = FirImage::new(dst_w, dst_h, pixel_type);

    let mut resizer = Resizer::new();
    let options = ResizeOptions::new().resize_alg(ResizeAlg::Convolution(FilterType::Lanczos3));
    resizer
        .resize(&src_image, &mut dst_image, &options)
        .map_err(|e| format!("RESIZE_FAILED: {e}"))?;

    let raw = dst_image.into_vec();
    if has_alpha {
        let buf = image::RgbaImage::from_raw(dst_w, dst_h, raw)
            .ok_or_else(|| "RESIZE_BUFFER_MISMATCH".to_string())?;
        Ok(DynamicImage::ImageRgba8(buf))
    } else {
        let buf = image::RgbImage::from_raw(dst_w, dst_h, raw)
            .ok_or_else(|| "RESIZE_BUFFER_MISMATCH".to_string())?;
        Ok(DynamicImage::ImageRgb8(buf))
    }
}

fn encode_webp(img: &DynamicImage, quality: u8) -> Result<Vec<u8>, String> {
    let quality_f32 = f32::from(quality.clamp(1, 100));
    match img {
        DynamicImage::ImageRgba8(rgba) => {
            let encoder = webp::Encoder::from_rgba(rgba.as_raw(), rgba.width(), rgba.height());
            Ok(encoder.encode(quality_f32).to_vec())
        }
        DynamicImage::ImageRgb8(rgb) => {
            let encoder = webp::Encoder::from_rgb(rgb.as_raw(), rgb.width(), rgb.height());
            Ok(encoder.encode(quality_f32).to_vec())
        }
        other => {
            let rgb = other.to_rgb8();
            let encoder = webp::Encoder::from_rgb(rgb.as_raw(), rgb.width(), rgb.height());
            Ok(encoder.encode(quality_f32).to_vec())
        }
    }
}

pub(crate) type ProcessedImage = (Vec<u8>, Option<Vec<u8>>, u8);

pub(crate) fn process_static_image_core(
    data: &[u8],
    max_edge: u32,
    qualities: &[u8],
    max_output_bytes: Option<usize>,
    thumb_max_edge: Option<u32>,
    max_pixels: u64,
) -> Result<ProcessedImage, String> {
    if qualities.is_empty() {
        return Err("INVALID_QUALITY: empty quality list".to_string());
    }

    let reader = ImageReader::new(Cursor::new(data))
        .with_guessed_format()
        .map_err(|e| format!("INVALID_IMAGE: {e}"))?;

    let (w, h) = reader
        .into_dimensions()
        .map_err(|e| format!("INVALID_IMAGE: {e}"))?;
    let total_pixels = u64::from(w) * u64::from(h);
    if total_pixels > max_pixels {
        return Err(format!("DECOMPRESSION_BOMB: {w}x{h} exceeds {max_pixels}"));
    }

    let decoded = ImageReader::new(Cursor::new(data))
        .with_guessed_format()
        .map_err(|e| format!("INVALID_IMAGE: {e}"))?
        .decode()
        .map_err(|e| format!("INVALID_IMAGE: {e}"))?;

    let has_alpha = decoded.color().has_alpha();
    let main_img = resize_to_edge(&decoded, max_edge, has_alpha)?;

    let mut chosen_bytes = Vec::new();
    let mut chosen_quality = qualities[0];
    for &q in qualities {
        let encoded = encode_webp(&main_img, q)?;
        chosen_quality = q;
        let under_limit = max_output_bytes.is_none_or(|limit| encoded.len() <= limit);
        chosen_bytes = encoded;
        if under_limit {
            break;
        }
    }

    let thumb_bytes = match thumb_max_edge {
        Some(edge) if edge > 0 => {
            let thumb_img = resize_to_edge(&decoded, edge, has_alpha)?;
            Some(encode_webp(&thumb_img, chosen_quality)?)
        }
        _ => None,
    };

    Ok((chosen_bytes, thumb_bytes, chosen_quality))
}

#[pyfunction]
#[pyo3(signature = (data, max_edge, qualities, max_output_bytes=None, thumb_max_edge=None, max_pixels=64_000_000))]
pub fn process_static_image(
    py: Python<'_>,
    data: &[u8],
    max_edge: u32,
    qualities: Vec<u8>,
    max_output_bytes: Option<usize>,
    thumb_max_edge: Option<u32>,
    max_pixels: u64,
) -> PyResult<ProcessedImage> {
    py.detach(|| {
        process_static_image_core(
            data,
            max_edge,
            &qualities,
            max_output_bytes,
            thumb_max_edge,
            max_pixels,
        )
    })
    .map_err(|err| {
        if err.starts_with("DECOMPRESSION_BOMB:") || err.starts_with("INVALID_") {
            PyValueError::new_err(err)
        } else {
            PyRuntimeError::new_err(err)
        }
    })
}
