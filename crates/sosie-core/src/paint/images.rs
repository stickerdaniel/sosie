use crate::limits::{LimitError, Limits};
use std::fmt;
use std::io::Cursor;
use zune_jpeg::zune_core::colorspace::ColorSpace;
use zune_jpeg::zune_core::options::DecoderOptions;
use zune_jpeg::JpegDecoder;

#[derive(Clone, PartialEq, Eq)]
pub struct Bitmap {
    pub width: u32,
    pub height: u32,
    pub premultiplied: Vec<u8>,
}

impl fmt::Debug for Bitmap {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Bitmap({}x{})", self.width, self.height)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum ImageError {
    Limit(LimitError),
    Unsupported,
    Corrupt(String),
}

impl ImageError {
    pub fn code(&self) -> &'static str {
        match self {
            ImageError::Limit(e) => e.code(),
            ImageError::Unsupported => "image-unsupported",
            ImageError::Corrupt(_) => "image-corrupt",
        }
    }
}

impl fmt::Display for ImageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ImageError::Limit(e) => write!(f, "{}: {e}", e.code()),
            ImageError::Unsupported => {
                write!(f, "{}: the image is neither PNG nor JPEG", self.code())
            }
            ImageError::Corrupt(why) => write!(f, "{}: {why}", self.code()),
        }
    }
}

impl std::error::Error for ImageError {}

impl From<LimitError> for ImageError {
    fn from(e: LimitError) -> Self {
        ImageError::Limit(e)
    }
}

pub fn decode(bytes: &[u8], limits: &Limits) -> Result<Bitmap, ImageError> {
    limits.image_bytes(bytes.len())?;
    let (width, height, rgba) = if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        png_rgba(bytes, limits)?
    } else if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        jpeg_rgba(bytes, limits)?
    } else {
        return Err(ImageError::Unsupported);
    };
    Ok(Bitmap {
        width,
        height,
        premultiplied: premultiply(rgba),
    })
}

const PNG_SETUP_BYTES: u64 = 64 * 1024;

fn png_working_bytes(row: u64) -> u64 {
    const KIB: u64 = 1024;
    let shift_back = (4 * row).next_multiple_of(64).max(128 * KIB);
    2 * (shift_back + 3 * row + 64 * KIB) + row
}

struct PngPlan {
    width: u32,
    height: u32,
    rgba: u64,
    reserved: u64,
}

fn png_plan(bytes: &[u8], limits: &Limits) -> Result<PngPlan, ImageError> {
    let truncated = || ImageError::Corrupt("PNG chunk runs past the end".to_string());
    let be = |at: usize| -> Result<u32, ImageError> {
        let b = bytes.get(at..at + 4).ok_or_else(truncated)?;
        Ok(u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
    };
    let mut at = 8;
    let mut header: Option<(u32, u32, u64)> = None;
    let mut retained: u64 = 0;
    loop {
        let len = be(at)? as usize;
        let end = at
            .checked_add(12)
            .and_then(|v| v.checked_add(len))
            .filter(|&end| end <= bytes.len())
            .ok_or_else(truncated)?;
        let kind = &bytes[at + 4..at + 8];
        let data = &bytes[at + 8..end - 4];
        match (kind, header) {
            (b"IHDR", None) if data.len() == 13 => {
                let channels = match data[9] {
                    0 | 3 => 1,
                    4 => 2,
                    2 => 3,
                    6 => 4,
                    other => return Err(ImageError::Corrupt(format!("PNG color type {other}"))),
                };
                let (width, height) = (be(at + 8)?, be(at + 12)?);
                let bits = u64::from(width) * channels * u64::from(data[8]);
                header = Some((width, height, 1 + bits.div_ceil(8)));
            }
            (_, None) => return Err(ImageError::Corrupt("PNG without IHDR first".to_string())),
            (b"IEND", Some(_)) => break,
            (b"IDAT", Some(_)) => {}
            (_, Some(_)) => retained += len as u64,
        }
        at = end;
    }
    let (width, height, row) = header.ok_or_else(truncated)?;
    let rgba = limits.image_size(width, height)?;
    let reserved = rgba
        .saturating_mul(2)
        .saturating_add(png_working_bytes(row))
        .saturating_add(4 * u64::from(width))
        .saturating_add(2 * retained)
        .saturating_add(PNG_SETUP_BYTES);
    Ok(PngPlan {
        width,
        height,
        rgba,
        reserved,
    })
}

fn png_rgba(bytes: &[u8], limits: &Limits) -> Result<(u32, u32, Vec<u8>), ImageError> {
    let plan = png_plan(bytes, limits)?;
    let rest = limits
        .max_decoded_bytes
        .checked_sub(plan.reserved)
        .filter(|&r| r > 0)
        .ok_or(ImageError::Limit(LimitError::DecodedBytes {
            bytes: plan.reserved,
            max: limits.max_decoded_bytes,
        }))?;
    let mut decoder = png::Decoder::new_with_limits(
        Cursor::new(bytes),
        png::Limits {
            bytes: usize::try_from(rest).unwrap_or(usize::MAX),
        },
    );
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    decoder.set_ignore_text_chunk(true);
    decoder.set_ignore_iccp_chunk(true);
    let mut reader = decoder.read_info().map_err(|e| png_error(e, rest))?;
    let size = reader
        .output_buffer_size()
        .filter(|&size| size as u64 <= plan.rgba)
        .ok_or(ImageError::Limit(LimitError::ImageSize {
            width: plan.width,
            height: plan.height,
        }))?;
    let mut buf = vec![0; size];
    let info = reader
        .next_frame(&mut buf)
        .map_err(|e| png_error(e, rest))?;
    drop(reader);
    let (w, h) = (info.width, info.height);
    let line = info.line_size;
    let channels = match info.color_type {
        png::ColorType::Grayscale => 1,
        png::ColorType::GrayscaleAlpha => 2,
        png::ColorType::Rgb => 3,
        png::ColorType::Rgba => 4,
        png::ColorType::Indexed => return Err(ImageError::Unsupported),
    };
    let mut rgba = Vec::with_capacity(w as usize * h as usize * 4);
    for y in 0..h as usize {
        let row = &buf[y * line..y * line + w as usize * channels];
        for px in row.chunks_exact(channels) {
            rgba.extend_from_slice(&match *px {
                [v] => [v, v, v, 255],
                [v, a] => [v, v, v, a],
                [r, g, b] => [r, g, b, 255],
                [r, g, b, a] => [r, g, b, a],
                _ => unreachable!("chunks_exact yields {channels} samples"),
            });
        }
    }
    Ok((w, h, rgba))
}

fn png_error(e: png::DecodingError, budget: u64) -> ImageError {
    match e {
        png::DecodingError::LimitsExceeded => {
            ImageError::Limit(LimitError::DecoderBytes { max: budget })
        }
        e => ImageError::Corrupt(e.to_string()),
    }
}

fn jpeg_rgba(bytes: &[u8], limits: &Limits) -> Result<(u32, u32, Vec<u8>), ImageError> {
    let corrupt = |e: zune_jpeg::errors::DecodeErrors| ImageError::Corrupt(format!("{e:?}"));
    let side = limits.max_image_side as usize;
    let options = DecoderOptions::default()
        .set_max_width(side)
        .set_max_height(side)
        .jpeg_set_out_colorspace(ColorSpace::RGBA);
    let mut decoder = JpegDecoder::new_with_options(Cursor::new(bytes), options);
    decoder.decode_headers().map_err(corrupt)?;
    let info = decoder
        .info()
        .ok_or_else(|| ImageError::Corrupt("JPEG header without a frame".to_string()))?;
    let (width, height) = (u32::from(info.width), u32::from(info.height));
    limits.image_size(width, height)?;
    let rgba = decoder.decode().map_err(corrupt)?;
    if rgba.len() != width as usize * height as usize * 4 {
        return Err(ImageError::Corrupt(format!(
            "JPEG decoded to {} bytes for {width} by {height} px",
            rgba.len()
        )));
    }
    Ok((width, height, rgba))
}

fn premultiply(mut rgba: Vec<u8>) -> Vec<u8> {
    for px in rgba.as_chunks_mut::<4>().0 {
        let a = px[3] as u32;
        if a == 255 {
            continue;
        }
        for c in &mut px[..3] {
            let v = *c as u32 * a + 128;
            *c = ((v + (v >> 8)) >> 8) as u8;
        }
    }
    rgba
}

pub(crate) fn sample(bitmap: &Bitmap, x: f32, y: f32) -> [u32; 4] {
    let (w, h) = (bitmap.width as i64, bitmap.height as i64);
    let fx = x.floor();
    let fy = y.floor();
    let (tx, ty) = (x - fx, y - fy);
    let at = |ix: i64, iy: i64| -> [f32; 4] {
        let i = ((iy.clamp(0, h - 1) * w + ix.clamp(0, w - 1)) * 4) as usize;
        let p = &bitmap.premultiplied[i..i + 4];
        [p[0] as f32, p[1] as f32, p[2] as f32, p[3] as f32]
    };
    let (ix, iy) = (fx as i64, fy as i64);
    let (a, b, c, d) = (
        at(ix, iy),
        at(ix + 1, iy),
        at(ix, iy + 1),
        at(ix + 1, iy + 1),
    );
    std::array::from_fn(|k| {
        let top = a[k] + (b[k] - a[k]) * tx;
        let bottom = c[k] + (d[k] - c[k]) * tx;
        (top + (bottom - top) * ty).round().clamp(0.0, 255.0) as u32
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(w: u32, h: u32, color: png::ColorType, data: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut enc = png::Encoder::new(&mut out, w, h);
        enc.set_color(color);
        enc.set_depth(png::BitDepth::Eight);
        let mut writer = enc.write_header().unwrap();
        writer.write_image_data(data).unwrap();
        writer.finish().unwrap();
        out
    }

    #[test]
    fn png_pixels_come_back_premultiplied() {
        let bytes = png(
            2,
            1,
            png::ColorType::Rgba,
            &[255, 0, 0, 255, 0, 0, 255, 128],
        );
        let b = decode(&bytes, &Limits::default()).unwrap();
        assert_eq!((b.width, b.height), (2, 1));
        assert_eq!(b.premultiplied, vec![255, 0, 0, 255, 0, 0, 128, 128]);
        let gray = png(1, 1, png::ColorType::Grayscale, &[7]);
        assert_eq!(
            decode(&gray, &Limits::default()).unwrap().premultiplied,
            vec![7, 7, 7, 255]
        );
    }

    #[test]
    fn a_budget_without_room_for_the_decoder_fails_as_too_large() {
        let bytes = png(1024, 1024, png::ColorType::Rgba, &vec![0; 1024 * 1024 * 4]);
        for max in [6 << 20, 8 << 20, (8 << 20) + (64 << 10)] {
            let limits = Limits {
                max_decoded_bytes: max,
                ..Limits::default()
            };
            assert_eq!(
                decode(&bytes, &limits).unwrap_err().code(),
                "image-too-large",
                "{max}"
            );
        }
        let roomy = Limits {
            max_decoded_bytes: 9 << 20,
            ..Limits::default()
        };
        assert_eq!(decode(&bytes, &roomy).unwrap().width, 1024);
    }

    #[test]
    fn a_decoder_over_its_share_reports_the_limit() {
        let bytes = png(1024, 1024, png::ColorType::Rgba, &vec![0; 1024 * 1024 * 4]);
        let one_byte_left = Limits {
            max_decoded_bytes: png_plan(&bytes, &Limits::default()).unwrap().reserved + 1,
            ..Limits::default()
        };
        let err = decode(&bytes, &one_byte_left).unwrap_err();
        assert_eq!(err.code(), "image-too-large", "{err}");
    }

    #[test]
    fn a_huge_header_under_widened_limits_is_too_large() {
        let mut bytes = b"\x89PNG\r\n\x1a\n".to_vec();
        bytes.extend(13u32.to_be_bytes());
        bytes.extend(b"IHDR");
        bytes.extend(2_147_483_647u32.to_be_bytes());
        bytes.extend(1_073_741_825u32.to_be_bytes());
        bytes.extend([8, 6, 0, 0, 0, 0, 0, 0, 0]);
        bytes.extend(0u32.to_be_bytes());
        bytes.extend(b"IEND");
        bytes.extend([0, 0, 0, 0]);
        let wide = Limits {
            max_image_side: u32::MAX,
            max_image_pixels: u64::MAX,
            max_decoded_bytes: u64::MAX,
            ..Limits::default()
        };
        assert_eq!(decode(&bytes, &wide).unwrap_err().code(), "image-too-large");
    }

    #[test]
    fn oversized_images_fail_before_decoding() {
        let bytes = png(3, 2, png::ColorType::Rgb, &[0; 18]);
        let narrow = Limits {
            max_image_side: 2,
            ..Limits::default()
        };
        assert_eq!(
            decode(&bytes, &narrow).unwrap_err().code(),
            "image-too-large"
        );
        let small = Limits {
            max_image_bytes: bytes.len() - 1,
            ..Limits::default()
        };
        assert_eq!(
            decode(&bytes, &small).unwrap_err().code(),
            "image-too-large"
        );
    }

    #[test]
    fn unknown_and_truncated_bytes_fail_with_their_codes() {
        assert_eq!(
            decode(b"GIF89a", &Limits::default()).unwrap_err().code(),
            "image-unsupported"
        );
        let bytes = png(4, 4, png::ColorType::Rgb, &[9; 48]);
        let cut = &bytes[..bytes.len() - 20];
        assert_eq!(
            decode(cut, &Limits::default()).unwrap_err().code(),
            "image-corrupt"
        );
        assert_eq!(
            decode(&[0xff, 0xd8, 0xff, 0xe0, 0, 16], &Limits::default())
                .unwrap_err()
                .code(),
            "image-corrupt"
        );
    }
}
