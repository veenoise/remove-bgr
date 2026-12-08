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

/// Downscales `img` so its longest side is at most `max_dim`, preserving aspect ratio.
/// Images already within `max_dim` are returned unchanged.
pub fn downscale_to_max_dimension(
    img: DynamicImage,
    max_dim: u32,
) -> Result<DynamicImage, ApiError> {
    let (w, h) = (img.width(), img.height());
    let longest = w.max(h);
    if longest <= max_dim || max_dim == 0 {
        return Ok(img);
    }

    let scale = max_dim as f64 / longest as f64;
    let new_w = ((w as f64 * scale).round() as u32).max(1);
    let new_h = ((h as f64 * scale).round() as u32).max(1);

    let rgb = img.to_rgb8();
    let src = FirImage::from_vec_u8(w, h, rgb.into_raw(), PixelType::U8x3)
        .map_err(|e| ApiError::InferenceFailed(format!("downscale source buffer error: {e}")))?;
    let mut dst = FirImage::new(new_w, new_h, PixelType::U8x3);

    let mut resizer = Resizer::new();
    let options = ResizeOptions::new().resize_alg(ResizeAlg::Convolution(FilterType::Bilinear));
    resizer
        .resize(&src, &mut dst, Some(&options))
        .map_err(|e| ApiError::InferenceFailed(format!("downscale resize error: {e}")))?;

    let resized = image::RgbImage::from_raw(new_w, new_h, dst.into_vec())
        .ok_or_else(|| ApiError::InferenceFailed("failed to build downscaled image".to_string()))?;
    Ok(DynamicImage::ImageRgb8(resized))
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

/// Normalizes the predicted mask, resizes it back to original dimensions, optionally refines it
/// using a user-painted guide mask, applies it as the alpha channel, and freshly encodes the image.
pub fn apply_mask_and_encode(
    original: &DynamicImage,
    mask: &[f32],
    mask_size: u32,
    format: OutputFormat,
) -> Result<Vec<u8>, ApiError> {
    apply_mask_with_guide_and_encode(original, mask, mask_size, None, format)
}

/// Same as [`apply_mask_and_encode`], with an optional user-painted guide mask for edge-snapping
/// keep/erase assistance.
pub fn apply_mask_with_guide_and_encode(
    original: &DynamicImage,
    mask: &[f32],
    mask_size: u32,
    guide: Option<&DynamicImage>,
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

    let mut alpha = dst_mask.into_vec();
    if let Some(guide_img) = guide {
        refine_mask_with_guide(&orig_rgb, orig_w, orig_h, &mut alpha, guide_img)?;
    }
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

#[derive(Clone, Copy, PartialEq, Eq)]
enum GuideHint {
    Neutral,
    Keep,
    Erase,
}

fn classify_guide_pixel(r: u8, g: u8, b: u8, a: u8) -> GuideHint {
    if a < 128 {
        return GuideHint::Neutral;
    }
    if g > r.saturating_add(30) && g >= 120 {
        return GuideHint::Keep;
    }
    if r > g.saturating_add(30) && r >= 120 {
        return GuideHint::Erase;
    }
    if r >= 200 && g >= 200 && b >= 200 {
        return GuideHint::Keep;
    }
    if r <= 55 && g <= 55 && b <= 55 {
        return GuideHint::Erase;
    }
    GuideHint::Neutral
}

/// Refines `alpha` in-place using a user-painted `guide` image.
///
/// Green/white strokes force keep (`255`) and red/black strokes force erase (`0`).
/// Near stroke edges (within 12 px), neutral pixels with similar RGB color to the
/// hinted region are snapped toward keep or erase.
pub fn refine_mask_with_guide(
    orig_rgb: &image::RgbImage,
    orig_w: u32,
    orig_h: u32,
    alpha: &mut [u8],
    guide: &DynamicImage,
) -> Result<(), ApiError> {
    let guide_rgba = if guide.width() == orig_w && guide.height() == orig_h {
        guide.to_rgba8()
    } else {
        let src_rgba = guide.to_rgba8();
        let src_img = FirImage::from_vec_u8(
            guide.width(),
            guide.height(),
            src_rgba.into_raw(),
            PixelType::U8x4,
        )
        .map_err(|e| ApiError::InvalidImage(format!("guide mask buffer error: {e}")))?;
        let mut dst_img = FirImage::new(orig_w, orig_h, PixelType::U8x4);
        let mut resizer = Resizer::new();
        let opts = ResizeOptions::new().resize_alg(ResizeAlg::Nearest);
        resizer
            .resize(&src_img, &mut dst_img, Some(&opts))
            .map_err(|e| ApiError::InvalidImage(format!("guide mask resize error: {e}")))?;
        RgbaImage::from_raw(orig_w, orig_h, dst_img.into_vec()).ok_or_else(|| {
            ApiError::InvalidImage("failed to reconstruct resized guide mask".to_string())
        })?
    };

    let w = orig_w as usize;
    let h = orig_h as usize;
    let total = w * h;
    if alpha.len() != total {
        return Err(ApiError::InferenceFailed(
            "alpha buffer length mismatch during guide refinement".to_string(),
        ));
    }

    let mut hints = vec![GuideHint::Neutral; total];
    let mut has_hints = false;
    for (idx, px) in guide_rgba.pixels().enumerate() {
        let hint = classify_guide_pixel(px[0], px[1], px[2], px[3]);
        if hint != GuideHint::Neutral {
            hints[idx] = hint;
            has_hints = true;
            alpha[idx] = match hint {
                GuideHint::Keep => 255,
                GuideHint::Erase => 0,
                GuideHint::Neutral => alpha[idx],
            };
        }
    }

    if !has_hints {
        return Ok(());
    }

    let orig_raw = orig_rgb.as_raw();
    let mut keep_w = vec![0.0_f32; total];
    let mut erase_w = vec![0.0_f32; total];

    const RADIUS: isize = 12;
    const RADIUS_SQ: isize = RADIUS * RADIUS;
    const TWO_SIGMA_COLOR_SQ: f32 = 2.0 * 40.0 * 40.0;
    const MAX_BOUNDARY_PIXELS: usize = 60_000;

    // Collect stroke boundary pixels, capped to prevent DoS from adversarial checkerboard guides.
    let mut boundary_pixels = Vec::new();
    for y in 0..h {
        for x in 0..w {
            let idx = y * w + x;
            if hints[idx] == GuideHint::Neutral {
                continue;
            }
            let is_boundary = (x > 0 && hints[idx - 1] == GuideHint::Neutral)
                || (x + 1 < w && hints[idx + 1] == GuideHint::Neutral)
                || (y > 0 && hints[idx - w] == GuideHint::Neutral)
                || (y + 1 < h && hints[idx + w] == GuideHint::Neutral);
            if is_boundary {
                boundary_pixels.push((x, y, idx));
                if boundary_pixels.len() > MAX_BOUNDARY_PIXELS {
                    return Ok(());
                }
            }
        }
    }

    for (x, y, idx) in boundary_pixels {
        let hint = hints[idx];
        let hr = orig_raw[idx * 3] as f32;
        let hg = orig_raw[idx * 3 + 1] as f32;
        let hb = orig_raw[idx * 3 + 2] as f32;

        let y_min = (y as isize - RADIUS).max(0) as usize;
        let y_max = (y as isize + RADIUS).min(h as isize - 1) as usize;
        let x_min = (x as isize - RADIUS).max(0) as usize;
        let x_max = (x as isize + RADIUS).min(w as isize - 1) as usize;

        for ny in y_min..=y_max {
            let dy = ny as isize - y as isize;
            for nx in x_min..=x_max {
                let dx = nx as isize - x as isize;
                let dist_sq = dx * dx + dy * dy;
                if dist_sq == 0 || dist_sq > RADIUS_SQ {
                    continue;
                }
                let n_idx = ny * w + nx;
                if hints[n_idx] != GuideHint::Neutral {
                    continue;
                }

                let nr = orig_raw[n_idx * 3] as f32;
                let ng = orig_raw[n_idx * 3 + 1] as f32;
                let nb = orig_raw[n_idx * 3 + 2] as f32;
                let color_dist_sq =
                    (nr - hr) * (nr - hr) + (ng - hg) * (ng - hg) + (nb - hb) * (nb - hb);

                let spatial = 1.0 - ((dist_sq as f32).sqrt() / (RADIUS as f32 + 1.0));
                let color_sim = (-color_dist_sq / TWO_SIGMA_COLOR_SQ).exp();
                let weight = spatial * color_sim;

                match hint {
                    GuideHint::Keep => {
                        if weight > keep_w[n_idx] {
                            keep_w[n_idx] = weight;
                        }
                    }
                    GuideHint::Erase => {
                        if weight > erase_w[n_idx] {
                            erase_w[n_idx] = weight;
                        }
                    }
                    GuideHint::Neutral => {}
                }
            }
        }
    }

    for idx in 0..total {
        if hints[idx] != GuideHint::Neutral {
            continue;
        }
        let kw = keep_w[idx];
        let ew = erase_w[idx];
        if kw <= 0.0 && ew <= 0.0 {
            continue;
        }
        let (target, strength) = if kw >= ew {
            (255.0_f32, kw.clamp(0.0, 1.0))
        } else {
            (0.0_f32, ew.clamp(0.0, 1.0))
        };
        let blended = (1.0 - strength) * (alpha[idx] as f32) + strength * target;
        alpha[idx] = blended.round().clamp(0.0, 255.0) as u8;
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{GenericImageView, ImageBuffer, Rgb};

    fn make_test_png(width: u32, height: u32) -> Vec<u8> {
        let img: ImageBuffer<Rgb<u8>, Vec<u8>> = ImageBuffer::from_fn(width, height, |x, y| {
            Rgb([(x % 255) as u8, (y % 255) as u8, 128])
        });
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

    #[test]
    fn refine_mask_with_guide_snaps_to_color_edges() {
        // Left half (x < 16): red subject; right half (x >= 16): blue background.
        let orig_rgb: image::RgbImage = ImageBuffer::from_fn(32, 16, |x, _| {
            if x < 16 {
                Rgb([210, 40, 40])
            } else {
                Rgb([30, 80, 220])
            }
        });
        let mut alpha = vec![0_u8; 32 * 16];

        // Paint a small green Keep hint at x=12, y=8 inside the red region.
        let mut guide_rgba = RgbaImage::new(32, 16);
        for x in 10..=13 {
            guide_rgba.put_pixel(x, 8, Rgba([40, 220, 40, 255]));
        }
        let guide = DynamicImage::ImageRgba8(guide_rgba);

        refine_mask_with_guide(&orig_rgb, 32, 16, &mut alpha, &guide).unwrap();

        // Direct hinted pixel is kept (255).
        assert_eq!(alpha[8 * 32 + 12], 255);
        // Neighbor inside same-colored red region (x=15, y=8) snaps strongly toward Keep.
        assert!(
            alpha[8 * 32 + 15] > 180,
            "expected red neighbor to snap keep, got {}",
            alpha[8 * 32 + 15]
        );
        // Neighbor across the color edge in blue region (x=17, y=8) stays near 0.
        assert!(
            alpha[8 * 32 + 17] < 20,
            "expected blue neighbor to stay erased, got {}",
            alpha[8 * 32 + 17]
        );
    }

    #[test]
    fn downscale_preserves_aspect_ratio_and_skips_small_images() {
        let small = DynamicImage::ImageRgb8(ImageBuffer::new(800, 600));
        let unchanged = downscale_to_max_dimension(small, 1600).unwrap();
        assert_eq!(unchanged.dimensions(), (800, 600));

        let large = DynamicImage::ImageRgb8(ImageBuffer::new(3000, 1500));
        let scaled = downscale_to_max_dimension(large, 1600).unwrap();
        assert_eq!(scaled.dimensions(), (1600, 800));
    }
}
