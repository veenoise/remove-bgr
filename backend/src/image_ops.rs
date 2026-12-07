use crate::error::ApiError;
use fast_image_resize::images::Image as FirImage;
use fast_image_resize::{FilterType, PixelType, ResizeAlg, ResizeOptions, Resizer};
use image::{DynamicImage, ImageFormat, ImageReader, Limits, Rgba, RgbaImage};
use std::io::Cursor;

#[derive(Debug, Clone, Copy)]
pub struct ImageLimits {
    pub max_upload_bytes: usize,
    pub max_dimension: u32,
    pub max_pixels: u64,
    pub max_alloc_bytes: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OutputFormat {
    #[default]
    Png,
    Webp,
}

impl OutputFormat {
    pub fn from_query(raw: Option<&str>) -> Result<Self, ApiError> {
        match raw.map(str::trim).filter(|s| !s.is_empty()) {
            None | Some("png") | Some("PNG") => Ok(Self::Png),
            Some("webp") | Some("WEBP") => Ok(Self::Webp),
            Some(other) => Err(ApiError::BadRequest(format!(
                "unsupported output format '{other}'; allowed: png, webp"
            ))),
        }
    }

    pub fn content_type(&self) -> &'static str {
        match self {
            Self::Png => "image/png",
            Self::Webp => "image/webp",
        }
    }

    pub fn extension(&self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Webp => "webp",
        }
    }
}

fn sniff_allowed_format(bytes: &[u8]) -> Result<ImageFormat, ApiError> {
    let kind = infer::get(bytes).ok_or_else(|| {
        ApiError::UnsupportedMediaType(
            "unrecognized file signature; only PNG, JPEG, and WebP images are accepted".to_string(),
        )
    })?;

    match kind.mime_type() {
        "image/png" => Ok(ImageFormat::Png),
        "image/jpeg" => Ok(ImageFormat::Jpeg),
        "image/webp" => Ok(ImageFormat::WebP),
        other => Err(ApiError::UnsupportedMediaType(format!(
            "detected '{other}'; only PNG, JPEG, and WebP images are accepted"
        ))),
    }
}

fn build_decode_limits(limits: &ImageLimits) -> Limits {
    let mut img_limits = Limits::default();
    img_limits.max_image_width = Some(limits.max_dimension);
    img_limits.max_image_height = Some(limits.max_dimension);
    img_limits.max_alloc = Some(limits.max_alloc_bytes);
    img_limits
}

/// Validates magic bytes, header dimensions, and decodes the image under strict memory limits.
pub fn validate_and_decode(bytes: &[u8], limits: &ImageLimits) -> Result<DynamicImage, ApiError> {
    if bytes.is_empty() {
        return Err(ApiError::BadRequest("empty image payload".to_string()));
    }
    if bytes.len() > limits.max_upload_bytes {
        return Err(ApiError::PayloadTooLarge {
            max_bytes: limits.max_upload_bytes,
        });
    }

    let format = sniff_allowed_format(bytes)?;

    // Step 1: Read dimensions from header before allocating pixel buffers.
    let dim_reader = ImageReader::with_format(Cursor::new(bytes), format);
    let (width, height) = dim_reader
        .into_dimensions()
        .map_err(|e| ApiError::InvalidImage(format!("failed to read image header: {e}")))?;

    let total_pixels = (width as u64).saturating_mul(height as u64);
    if width == 0
        || height == 0
        || width > limits.max_dimension
        || height > limits.max_dimension
        || total_pixels > limits.max_pixels
    {
        return Err(ApiError::ImageDimensionsExceeded {
            width,
            height,
            max_dimension: limits.max_dimension,
            max_pixels: limits.max_pixels,
        });
    }

    // Step 2: Decode with the same strict allocation caps.
    let mut decode_reader = ImageReader::with_format(Cursor::new(bytes), format);
    decode_reader.limits(build_decode_limits(limits));
    decode_reader
        .decode()
        .map_err(|e| ApiError::InvalidImage(format!("failed to decode image: {e}")))
}

/// Resizes the image to `model_size x model_size` RGB and converts to NCHW float32 tensor
/// normalized with IS-Net parameters: `(pixel / 255.0) - 0.5`.
pub fn preprocess_isnet(img: &DynamicImage, model_size: u32) -> Result<Vec<f32>, ApiError> {
    let rgb = img.to_rgb8();
    let (src_w, src_h) = rgb.dimensions();

    let src_image = FirImage::from_vec_u8(src_w, src_h, rgb.into_raw(), PixelType::U8x3)
        .map_err(|e| ApiError::InferenceFailed(format!("preprocess source buffer error: {e}")))?;

    let mut dst_image = FirImage::new(model_size, model_size, PixelType::U8x3);
    let mut resizer = Resizer::new();
    let options = ResizeOptions::new().resize_alg(ResizeAlg::Convolution(FilterType::Bilinear));
    resizer
        .resize(&src_image, &mut dst_image, Some(&options))
        .map_err(|e| ApiError::InferenceFailed(format!("preprocess resize error: {e}")))?;

    let resized = dst_image.into_vec();
    let plane_len = (model_size as usize) * (model_size as usize);
    let mut nchw = vec![0.0_f32; 3 * plane_len];

    for (idx, chunk) in resized.as_chunks::<3>().0.iter().enumerate() {
        nchw[idx] = (chunk[0] as f32 / 255.0) - 0.5;
        nchw[plane_len + idx] = (chunk[1] as f32 / 255.0) - 0.5;
        nchw[2 * plane_len + idx] = (chunk[2] as f32 / 255.0) - 0.5;
    }

    Ok(nchw)
}

/// Normalizes the predicted mask, resizes it back to original dimensions, applies it as the
/// alpha channel, and freshly encodes the image (stripping all EXIF/XMP/ICC/trailing data).
pub fn apply_mask_and_encode(
    original: &DynamicImage,
    mask: &[f32],
    mask_size: u32,
    format: OutputFormat,
) -> Result<Vec<u8>, ApiError> {
    let expected_len = (mask_size as usize) * (mask_size as usize);
    if mask.len() != expected_len {
        return Err(ApiError::InferenceFailed(format!(
            "unexpected mask length: got {}, expected {}",
            mask.len(),
            expected_len
        )));
    }

    let (min_val, max_val) = mask.iter().copied().fold(
        (f32::INFINITY, f32::NEG_INFINITY),
        |(min_acc, max_acc), v| (min_acc.min(v), max_acc.max(v)),
    );

    let span = max_val - min_val;
    let mask_u8: Vec<u8> = if !span.is_finite() || span < 1e-6 {
        vec![0_u8; expected_len]
    } else {
        mask.iter()
            .map(|&v| (((v - min_val) / span).clamp(0.0, 1.0) * 255.0).round() as u8)
            .collect()
    };

    let orig_rgb = original.to_rgb8();
    let (orig_w, orig_h) = orig_rgb.dimensions();

    let src_mask = FirImage::from_vec_u8(mask_size, mask_size, mask_u8, PixelType::U8)
        .map_err(|e| ApiError::InferenceFailed(format!("mask buffer error: {e}")))?;
    let mut dst_mask = FirImage::new(orig_w, orig_h, PixelType::U8);

    let mut resizer = Resizer::new();
    let options = ResizeOptions::new().resize_alg(ResizeAlg::Convolution(FilterType::Bilinear));
    resizer
        .resize(&src_mask, &mut dst_mask, Some(&options))
        .map_err(|e| ApiError::InferenceFailed(format!("mask resize error: {e}")))?;

    let alpha = dst_mask.into_vec();
    let mut out_rgba = RgbaImage::new(orig_w, orig_h);

    for (idx, (rgb_px, out_px)) in orig_rgb.pixels().zip(out_rgba.pixels_mut()).enumerate() {
        *out_px = Rgba([rgb_px[0], rgb_px[1], rgb_px[2], alpha[idx]]);
    }

    let mut encoded = Vec::new();
    let mut cursor = Cursor::new(&mut encoded);
    let img_format = match format {
        OutputFormat::Png => ImageFormat::Png,
        OutputFormat::Webp => ImageFormat::WebP,
    };

    DynamicImage::ImageRgba8(out_rgba)
        .write_to(&mut cursor, img_format)
        .map_err(|e| ApiError::InferenceFailed(format!("output encode error: {e}")))?;

    Ok(encoded)
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{GenericImageView, ImageBuffer, Rgb};

    fn make_test_png(width: u32, height: u32) -> Vec<u8> {
        let img: ImageBuffer<Rgb<u8>, Vec<u8>> =
            ImageBuffer::from_fn(width, height, |x, y| Rgb([(x % 255) as u8, (y % 255) as u8, 128]));
        let mut buf = Vec::new();
        DynamicImage::ImageRgb8(img)
            .write_to(&mut Cursor::new(&mut buf), ImageFormat::Png)
            .unwrap();
        buf
    }

    fn default_limits() -> ImageLimits {
        ImageLimits {
            max_upload_bytes: 1024 * 1024,
            max_dimension: 2048,
            max_pixels: 4_000_000,
            max_alloc_bytes: 64 * 1024 * 1024,
        }
    }

    #[test]
    fn rejects_svg_and_spoofed_text() {
        let limits = default_limits();
        let svg = b"<svg xmlns=\"http://www.w3.org/2000/svg\"><script>alert(1)</script></svg>";
        let err = validate_and_decode(svg, &limits).unwrap_err();
        assert!(matches!(err, ApiError::UnsupportedMediaType(_)));
    }

    #[test]
    fn rejects_oversized_payload() {
        let mut limits = default_limits();
        limits.max_upload_bytes = 32;
        let png = make_test_png(16, 16);
        let err = validate_and_decode(&png, &limits).unwrap_err();
        assert!(matches!(err, ApiError::PayloadTooLarge { .. }));
    }

    #[test]
    fn rejects_dimension_bomb() {
        let mut limits = default_limits();
        limits.max_dimension = 100;
        let png = make_test_png(120, 40);
        let err = validate_and_decode(&png, &limits).unwrap_err();
        assert!(matches!(err, ApiError::ImageDimensionsExceeded { .. }));
    }

    #[test]
    fn preprocess_and_encode_strips_trailing_bytes_and_adds_alpha() {
        let mut png = make_test_png(32, 24);
        png.extend_from_slice(b"TRAILING_POLYGLOT_PAYLOAD");

        let decoded = validate_and_decode(&png, &default_limits()).unwrap();
        let nchw = preprocess_isnet(&decoded, 64).unwrap();
        assert_eq!(nchw.len(), 3 * 64 * 64);

        let mut mask = vec![0.0_f32; 64 * 64];
        mask[0] = 1.0;
        let out_png = apply_mask_and_encode(&decoded, &mask, 64, OutputFormat::Png).unwrap();
        assert!(!out_png
            .windows(b"TRAILING_POLYGLOT_PAYLOAD".len())
            .any(|w| w == b"TRAILING_POLYGLOT_PAYLOAD"));

        let out_img = image::load_from_memory(&out_png).unwrap();
        assert_eq!(out_img.dimensions(), (32, 24));
        assert!(out_img.color().has_alpha());
    }
}
