use std::borrow::Cow;
use std::io::Cursor;

use fast_image_resize::{FilterType, ResizeAlg, ResizeOptions, Resizer};
use image::{DynamicImage, ImageReader};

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

// Move the existing pixel buffer for RGB8/RGBA8. Convert other formats only once,
// keeping the same 8-bit input for both the full-size image and its thumbnail.
fn webp_source(img: DynamicImage) -> DynamicImage {
    if img.color().has_alpha() {
        DynamicImage::ImageRgba8(img.into_rgba8())
    } else {
        DynamicImage::ImageRgb8(img.into_rgb8())
    }
}

fn resize_to_edge(
    img: Cow<'_, DynamicImage>,
    max_edge: u32,
) -> Result<Cow<'_, DynamicImage>, String> {
    let (w, h) = (img.width(), img.height());
    let (dst_w, dst_h) = resize_dimensions(w, h, max_edge);
    if dst_w == w && dst_h == h {
        return Ok(img);
    }

    let mut dst_image = if img.color().has_alpha() {
        DynamicImage::new_rgba8(dst_w, dst_h)
    } else {
        DynamicImage::new_rgb8(dst_w, dst_h)
    };

    let mut resizer = Resizer::new();
    let options = ResizeOptions::new().resize_alg(ResizeAlg::Convolution(FilterType::Lanczos3));
    resizer
        .resize(img.as_ref(), &mut dst_image, &options)
        .map_err(|e| format!("RESIZE_FAILED: {e}"))?;
    Ok(Cow::Owned(dst_image))
}

fn encode_webp(img: &DynamicImage, quality: u8) -> Result<webp::WebPMemory, String> {
    let quality_f32 = f32::from(quality.clamp(1, 100));
    webp::Encoder::from_image(img)
        .map_err(|e| format!("INVALID_IMAGE: {e}"))?
        .encode_simple(false, quality_f32)
        .map_err(|e| format!("WEBP_ENCODE_FAILED: {e:?}"))
}

pub type ProcessedImage = (Vec<u8>, Option<Vec<u8>>, u8);

pub fn process_static_image_core(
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

    let decoded = webp_source(decoded);
    // A thumbnail must use the original pixels. Otherwise the source can be
    // released immediately after resizing, before the encoder allocates memory.
    let (main_img, thumbnail) = match thumb_max_edge {
        Some(edge) if edge > 0 => (
            resize_to_edge(Cow::Borrowed(&decoded), max_edge)?,
            Some((&decoded, edge)),
        ),
        _ => (resize_to_edge(Cow::Owned(decoded), max_edge)?, None),
    };

    let mut chosen_bytes = Vec::new();
    let mut chosen_quality = qualities[0];
    for (i, &q) in qualities.iter().enumerate() {
        let encoded = encode_webp(&main_img, q)?;
        let under_limit = max_output_bytes.is_none_or(|limit| encoded.len() <= limit);
        if under_limit || i + 1 == qualities.len() {
            chosen_quality = q;
            chosen_bytes = encoded.to_vec();
            break;
        }
    }
    drop(main_img);

    let thumb_bytes = match thumbnail {
        Some((source, edge)) => {
            let thumb_img = resize_to_edge(Cow::Borrowed(source), edge)?;
            Some(encode_webp(&thumb_img, chosen_quality)?.to_vec())
        }
        _ => None,
    };

    Ok((chosen_bytes, thumb_bytes, chosen_quality))
}

/// Return None for single frames so they use the regular compression pipeline.
pub fn process_animation(
    data: &[u8],
    max_edge: u32,
    quality: u8,
    thumbnail: bool,
) -> Result<Option<ProcessedImage>, String> {
    use image::{AnimationDecoder, ImageDecoder};
    let invalid = |err: image::ImageError| format!("INVALID_IMAGE: {err}");
    let (dimensions, frames) = match image::guess_format(data).map_err(invalid)? {
        image::ImageFormat::Gif => {
            let reader = image::codecs::gif::GifDecoder::new(Cursor::new(data)).map_err(invalid)?;
            (reader.dimensions(), reader.into_frames())
        }
        image::ImageFormat::WebP
            if webp::BitstreamFeatures::new(data).is_some_and(|v| v.has_animation()) =>
        {
            let reader =
                image::codecs::webp::WebPDecoder::new(Cursor::new(data)).map_err(invalid)?;
            (reader.dimensions(), reader.into_frames())
        }
        _ => return Ok(None),
    };
    let (w, h) = dimensions;
    let (width, height) = resize_dimensions(w, h, max_edge);
    let pixels = u64::from(width) * u64::from(height);
    // Bound decoded buffers and encoder overhead independently of file size.
    if w == 0 || h == 0 || u64::from(w) * u64::from(h) > 16_000_000 {
        return Err("INVALID_IMAGE: animation dimensions".into());
    }
    let mut outputs = Vec::new();
    let mut time = 0i32;
    for (index, frame) in frames.enumerate() {
        if index >= 60 || pixels * (index as u64 + 1) > 24_000_000 {
            return Err("INVALID_IMAGE: animation exceeds frame budget".into());
        }
        let frame = frame.map_err(invalid)?;
        let (numerator, denominator) = frame.delay().numer_denom_ms();
        let duration = (numerator / denominator.max(1)).clamp(10, 16_777_215);
        let buffer = frame.into_buffer();
        if buffer.dimensions() != dimensions {
            return Err("INVALID_IMAGE: frame dimensions".into());
        }
        let img = resize_to_edge(Cow::Owned(DynamicImage::ImageRgba8(buffer)), max_edge)?;
        outputs.push((img.into_owned(), time));
        time += duration as i32;
    }
    if outputs.len() < 2 {
        return Ok(None);
    }
    let thumb = if thumbnail {
        let preview = resize_to_edge(Cow::Borrowed(&outputs[0].0), 400)?;
        Some(encode_webp(&preview, quality)?.to_vec())
    } else {
        None
    };
    let mut config = webp::WebPConfig::new().map_err(|_| "WebP configuration failed")?;
    config.quality = quality as f32;
    let mut encoder = webp::AnimEncoder::new(width, height, &config);
    for (img, time) in &outputs {
        encoder.add_frame(webp::AnimFrame::from_rgba(
            img.as_bytes(),
            width,
            height,
            *time,
        ));
    }
    let webp = encoder.try_encode().map_err(|_| "WebP animation failed")?;
    Ok(Some((webp.to_vec(), thumb, quality)))
}

#[test]
fn unchanged_images_reuse_pixel_buffers() {
    for img in [DynamicImage::new_rgb8(8, 4), DynamicImage::new_rgba8(8, 4)] {
        let pixels = img.as_bytes().as_ptr();
        let source = webp_source(img);
        assert_eq!(source.as_bytes().as_ptr(), pixels);
        let borrowed = resize_to_edge(Cow::Borrowed(&source), 0).unwrap();
        assert!(matches!(borrowed, Cow::Borrowed(_)));
        let frame = resize_to_edge(Cow::Owned(source), 8).unwrap().into_owned();
        assert_eq!(frame.as_bytes().as_ptr(), pixels);
    }
}

#[test]
fn png_conversion_preserves_color_alpha_and_quality_fallback() {
    use image::{ImageBuffer, ImageFormat, Luma, LumaA, Rgba};
    for input in [
        DynamicImage::ImageLuma16(ImageBuffer::from_pixel(8, 4, Luma([32896]))),
        DynamicImage::ImageLumaA8(ImageBuffer::from_pixel(8, 4, LumaA([170, 90]))),
        DynamicImage::ImageRgba16(ImageBuffer::from_pixel(
            8,
            4,
            Rgba([65535, 0, 45000, 25700]),
        )),
    ] {
        let mut png = Vec::new();
        input
            .write_to(&mut Cursor::new(&mut png), ImageFormat::Png)
            .unwrap();
        let reference = if input.color().has_alpha() {
            DynamicImage::ImageRgba8(input.to_rgba8())
        } else {
            DynamicImage::ImageRgb8(input.to_rgb8())
        };
        let (main, thumb, quality) =
            process_static_image_core(&png, 8, &[90, 60], Some(0), Some(4), 32).unwrap();
        assert_eq!(quality, 60);
        let expected = webp::Encoder::from_image(&reference).unwrap().encode(60.0);
        assert_eq!(main.as_slice(), &*expected);
        let thumb = image::load_from_memory(&thumb.unwrap()).unwrap();
        assert_eq!((thumb.width(), thumb.height()), (4, 2));
        assert_eq!(thumb.to_rgba8()[(0, 0)][3], reference.to_rgba8()[(0, 0)][3]);
    }
}

#[test]
fn animation_retains_frames_and_generates_preview() {
    let mut gif = Vec::new();
    {
        let mut encoder = image::codecs::gif::GifEncoder::new(&mut gif);
        for pixel in [[255, 0, 0, 255], [0, 255, 0, 255]] {
            let buffer = image::RgbaImage::from_pixel(16, 8, image::Rgba(pixel));
            encoder.encode_frame(image::Frame::new(buffer)).unwrap();
        }
    }
    let (data, preview, _) = process_animation(&gif, 8, 80, true).unwrap().unwrap();
    let features = webp::BitstreamFeatures::new(&data).unwrap();
    assert!(features.has_animation());
    assert_eq!((features.width(), features.height()), (8, 4));
    assert!(image::load_from_memory(&preview.unwrap()).is_ok());
    assert!(process_animation(&data, 8, 80, false).unwrap().is_some());
}
