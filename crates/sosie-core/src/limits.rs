use std::fmt;

pub const MAX_ATOM_PX: f32 = 32_768.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Limits {
    pub min_dpr: f32,
    pub max_dpr: f32,
    pub max_width_px: u32,
    pub max_height_px: u32,
    pub max_pixels: u64,
    pub max_html_bytes: usize,
    pub max_nesting: usize,
    pub min_width: f32,
    pub max_width: f32,
    pub min_font_scale: f32,
    pub max_font_scale: f32,
    pub max_image_bytes: usize,
    pub max_image_side: u32,
    pub max_image_pixels: u64,
    pub max_decoded_bytes: u64,
    pub max_media_bytes: usize,
    pub max_media_side: u32,
    pub max_media_pixels: u64,
    pub max_media_retained: u64,
    pub max_media_decoded: u64,
    pub max_media_work: u64,
}

impl Default for Limits {
    fn default() -> Self {
        Limits {
            min_dpr: 1.0,
            max_dpr: 4.0,
            max_width_px: 8_192,
            max_height_px: 32_768,
            max_pixels: 64_000_000,
            max_html_bytes: 1 << 20,
            max_nesting: 128,
            min_width: 200.0,
            max_width: 2_000.0,
            min_font_scale: 0.5,
            max_font_scale: 2.0,
            max_image_bytes: 5 << 20,
            max_image_side: 8_192,
            max_image_pixels: 16_000_000,
            max_decoded_bytes: 256 << 20,
            max_media_bytes: 10 << 20,
            max_media_side: 16_384,
            max_media_pixels: 16_000_000,
            max_media_retained: 192 << 20,
            max_media_decoded: 640 << 20,
            max_media_work: 256 << 20,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LimitError {
    Dpr { dpr: f32, min: f32, max: f32 },
    Size { width: f32, height: f32 },
    Width { px: u64, max: u32 },
    Height { px: u64, max: u32 },
    Pixels { pixels: u64, max: u64 },
    Bytes { pixels: u64 },
    Html { bytes: usize, max: usize },
    Nesting { depth: usize, max: usize },
    Attributes { max: u64 },
    Elements,
    SurfaceWidth { width: f32, min: f32, max: f32 },
    FontScale { scale: f32, min: f32, max: f32 },
    PageY { page_y: f32 },
    ImageBytes { bytes: usize, max: usize },
    ImageSize { width: u32, height: u32 },
    DecodedBytes { bytes: u64, max: u64 },
    DecoderBytes { max: u64 },
    SvgWork,
}

impl LimitError {
    pub fn code(&self) -> &'static str {
        match self {
            LimitError::Dpr { .. } => "dpr-out-of-range",
            LimitError::Size { .. } => "size-invalid",
            LimitError::Width { .. }
            | LimitError::Height { .. }
            | LimitError::Pixels { .. }
            | LimitError::Bytes { .. } => "output-too-large",
            LimitError::Html { .. } | LimitError::Attributes { .. } | LimitError::Elements => {
                "html-too-large"
            }
            LimitError::Nesting { .. } => "nesting-too-deep",
            LimitError::SurfaceWidth { .. } => "width-out-of-range",
            LimitError::FontScale { .. } => "font-scale-out-of-range",
            LimitError::PageY { .. } => "page-y-out-of-range",
            LimitError::ImageBytes { .. }
            | LimitError::ImageSize { .. }
            | LimitError::DecodedBytes { .. }
            | LimitError::DecoderBytes { .. }
            | LimitError::SvgWork => "image-too-large",
        }
    }
}

impl fmt::Display for LimitError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LimitError::Dpr { dpr, min, max } => write!(f, "dpr {dpr} is outside {min} to {max}"),
            LimitError::Size { width, height } => write!(
                f,
                "surface size {width} by {height} is not a positive finite size"
            ),
            LimitError::Width { px, max } => write!(f, "output width {px} px exceeds {max} px"),
            LimitError::Height { px, max } => write!(f, "output height {px} px exceeds {max} px"),
            LimitError::Pixels { pixels, max } => {
                write!(f, "output of {pixels} pixels exceeds {max} pixels")
            }
            LimitError::Html { bytes, max } => {
                write!(f, "HTML field of {bytes} bytes exceeds {max} bytes")
            }
            LimitError::Nesting { depth, max } => {
                write!(f, "element nesting of {depth} exceeds {max}")
            }
            LimitError::Attributes { max } => {
                write!(
                    f,
                    "the attributes need more than {max} comparisons of their names"
                )
            }
            LimitError::Elements => write!(f, "the HTML has too many elements"),
            LimitError::SurfaceWidth { width, min, max } => {
                write!(f, "width {width} px is outside {min} to {max} px")
            }
            LimitError::FontScale { scale, min, max } => {
                write!(f, "font scale {scale} is outside {min} to {max}")
            }
            LimitError::PageY { page_y } => {
                write!(f, "page y {page_y} px is outside 0 to 1")
            }
            LimitError::ImageBytes { bytes, max } => {
                write!(f, "encoded image of {bytes} bytes exceeds {max} bytes")
            }
            LimitError::ImageSize { width, height } => write!(
                f,
                "image of {width} by {height} px exceeds the side or pixel limit"
            ),
            LimitError::DecodedBytes { bytes, max } => {
                write!(f, "decoded images of {bytes} bytes exceed {max} bytes")
            }
            LimitError::DecoderBytes { max } => {
                write!(f, "the decoder needs more than the {max} bytes left")
            }
            LimitError::SvgWork => write!(
                f,
                "the SVG needs more elements, work or memory than its budget"
            ),
            LimitError::Bytes { pixels } => {
                write!(
                    f,
                    "output of {pixels} RGBA pixels exceeds the address space"
                )
            }
        }
    }
}

impl std::error::Error for LimitError {}

impl Limits {
    pub fn web() -> Self {
        Limits {
            max_height_px: 16_384,
            max_pixels: 24_000_000,
            max_image_side: 1_024,
            ..Limits::default()
        }
    }

    pub fn html(&self, html: &str) -> Result<(), LimitError> {
        if html.len() > self.max_html_bytes {
            return Err(LimitError::Html {
                bytes: html.len(),
                max: self.max_html_bytes,
            });
        }
        Ok(())
    }

    pub fn media(&self) -> Limits {
        Limits {
            max_image_bytes: self.max_media_bytes,
            max_image_side: self.max_media_side,
            max_image_pixels: self.max_media_pixels,
            ..*self
        }
    }

    pub(crate) fn max_decoding(&self, vector: bool) -> u64 {
        if vector {
            self.max_media_work
        } else {
            self.max_media_decoded
        }
    }

    pub fn image_bytes(&self, bytes: usize) -> Result<(), LimitError> {
        if bytes > self.max_image_bytes {
            return Err(LimitError::ImageBytes {
                bytes,
                max: self.max_image_bytes,
            });
        }
        Ok(())
    }

    pub(crate) fn image_size(&self, width: u32, height: u32) -> Result<u64, LimitError> {
        let pixels = width as u64 * height as u64;
        if width == 0
            || height == 0
            || width > self.max_image_side
            || height > self.max_image_side
            || pixels > self.max_image_pixels
        {
            return Err(LimitError::ImageSize { width, height });
        }
        let bytes = pixels.saturating_mul(4);
        if bytes > self.max_decoded_bytes {
            return Err(LimitError::DecodedBytes {
                bytes,
                max: self.max_decoded_bytes,
            });
        }
        Ok(bytes)
    }

    pub(crate) fn page_y(&self, page_y: f32) -> Result<(), LimitError> {
        if (0.0..1.0).contains(&page_y) {
            Ok(())
        } else {
            Err(LimitError::PageY { page_y })
        }
    }

    pub fn surface(&self, width: f32, font_scale: f32) -> Result<(), LimitError> {
        if !(width.is_finite() && width >= self.min_width && width <= self.max_width) {
            return Err(LimitError::SurfaceWidth {
                width,
                min: self.min_width,
                max: self.max_width,
            });
        }
        if !(font_scale.is_finite()
            && font_scale >= self.min_font_scale
            && font_scale <= self.max_font_scale)
        {
            return Err(LimitError::FontScale {
                scale: font_scale,
                min: self.min_font_scale,
                max: self.max_font_scale,
            });
        }
        Ok(())
    }

    pub fn dpr(&self, dpr: f32) -> Result<(), LimitError> {
        if !(dpr.is_finite() && dpr >= self.min_dpr && dpr <= self.max_dpr) {
            return Err(LimitError::Dpr {
                dpr,
                min: self.min_dpr,
                max: self.max_dpr,
            });
        }
        Ok(())
    }

    pub fn output(
        &self,
        width: f32,
        height: f32,
        dpr: f32,
    ) -> Result<(u32, u32, usize), LimitError> {
        self.dpr(dpr)?;
        if !(width.is_finite() && height.is_finite() && width > 0.0 && height > 0.0) {
            return Err(LimitError::Size { width, height });
        }
        let device = |v: f32| (v as f64 * dpr as f64).round().max(1.0);
        let (w, h) = (device(width), device(height));
        if w > self.max_width_px as f64 {
            return Err(LimitError::Width {
                px: w as u64,
                max: self.max_width_px,
            });
        }
        if h > self.max_height_px as f64 {
            return Err(LimitError::Height {
                px: h as u64,
                max: self.max_height_px,
            });
        }
        let (w, h) = (w as u64, h as u64);
        let pixels = w.saturating_mul(h);
        if pixels > self.max_pixels {
            return Err(LimitError::Pixels {
                pixels,
                max: self.max_pixels,
            });
        }
        let bytes = usize::try_from(pixels)
            .ok()
            .and_then(|p| p.checked_mul(4))
            .filter(|&b| isize::try_from(b).is_ok())
            .ok_or(LimitError::Bytes { pixels })?;
        Ok((w as u32, h as u32, bytes))
    }
}
