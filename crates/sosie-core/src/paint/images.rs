use super::arrived::Arrived;
use super::profile::{Chunks, Pixels, Profile};
use super::rows::{collect, packed, Cut, Halved, Rows, Scaled, Turned, Whole};
use super::sampler::{blend, blend_level, level_taps, taps, Upright};
use super::thirds::{mix_light, Thirds};
use super::turn::{self, Turn};
use crate::limits::{LimitError, Limits};
use std::fmt;
use std::io::Cursor;
use zune_jpeg::zune_core::colorspace::ColorSpace;
use zune_jpeg::zune_core::options::DecoderOptions;
use zune_jpeg::{JpegDecoder, JpegScale};

#[derive(Clone, Default, PartialEq, Eq)]
pub struct Bitmap {
    pub width: u32,
    pub height: u32,
    pub premultiplied: Vec<u8>,
    pub(super) turn: Turn,
    pub(super) whole: Option<(u32, u32)>,
}

impl Bitmap {
    pub(crate) fn upright_size(&self) -> (u32, u32) {
        self.turn.size((self.width, self.height))
    }

    pub(super) fn whole(&self) -> (u32, u32) {
        self.whole.unwrap_or((self.width, self.height))
    }

    fn level_of(self, whole: (u32, u32), turn: Turn) -> Bitmap {
        let smaller = whole != (self.width, self.height);
        Bitmap {
            turn,
            whole: smaller.then_some(whole),
            ..self
        }
    }

    pub(super) fn texel(&self, x: u32, y: u32) -> [u8; 4] {
        let at = (y * self.width + x) as usize;
        let texels = self.width as usize * self.height as usize;
        if self.premultiplied.len() == texels * 3 {
            let [r, g, b] = self.premultiplied.as_chunks::<3>().0[at];
            [r, g, b, 255]
        } else {
            self.premultiplied.as_chunks::<4>().0[at]
        }
    }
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
    } else if is_jpeg(bytes) {
        return jpeg_at(bytes, limits, |_| None);
    } else {
        return Err(ImageError::Unsupported);
    };
    Ok(Bitmap {
        width,
        height,
        premultiplied: premultiplied(rgba),
        turn: Turn::of(bytes),
        ..Bitmap::default()
    })
}

pub fn decode_media(bytes: &[u8], limits: &Limits) -> Result<Bitmap, ImageError> {
    let limits = limits.media();
    limits.image_bytes(bytes.len())?;
    let (width, height, rgba) = if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        gif_rgba(bytes, &limits)?
    } else if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        webp_rgba(bytes, &limits)?
    } else {
        return decode(bytes, &limits);
    };
    Ok(Bitmap {
        width,
        height,
        premultiplied: premultiplied(rgba),
        ..Bitmap::default()
    })
}

type GifFrame = (u32, u32, usize, usize, usize, usize);
type GifHeader<'b> = (gif::Decoder<Cursor<&'b [u8]>>, GifFrame);
type JpegHeader<'b> = (JpegDecoder<Cursor<&'b [u8]>>, u32, u32);

#[derive(Clone, Copy)]
pub(crate) struct MediaInfo {
    pub size: (u32, u32),
    pub natural: (u32, u32),
    pub turn: Turn,
    pub cost: u64,
    pub profile_work: u64,
    pub unread_profile: bool,
}

pub fn media_cost(bytes: &[u8], limits: &Limits) -> Result<u64, ImageError> {
    Ok(media_info(bytes, limits)?.cost)
}

pub(crate) fn media_info(bytes: &[u8], limits: &Limits) -> Result<MediaInfo, ImageError> {
    let limits = limits.media();
    limits.image_bytes(bytes.len())?;
    let mut profile = (Profile::Srgb, 0);
    let (size, cost) = if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        let (_, (width, height, _, _, fw, fh)) = gif_header(bytes, &limits)?;
        let pixels = u64::from(width) * u64::from(height) + fw as u64 * fh as u64;
        ((width, height), pixels * 4)
    } else if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        let mut decoder = webp::WebPDecoder::new(Cursor::new(bytes))
            .map_err(|e| ImageError::Corrupt(e.to_string()))?;
        let (width, height) = decoder.dimensions();
        profile = webp_profile(&mut decoder);
        ((width, height), limits.image_size(width, height)?)
    } else if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        let plan = png_plan(bytes, &limits)?;
        profile = plan.profile();
        ((plan.width, plan.height), plan.rgba)
    } else if is_jpeg(bytes) {
        let thirds = Thirds::of(bytes);
        let (decoder, width, height) = jpeg_header(bytes, thirds.as_ref(), &limits)?;
        profile = jpeg_profile(&decoder);
        ((width, height), limits.image_size(width, height)?)
    } else {
        return Err(ImageError::Unsupported);
    };
    let turn = Turn::of(bytes);
    Ok(MediaInfo {
        size: turn.size(size),
        natural: turn.size(turn::natural_size(bytes, size)),
        turn,
        cost,
        profile_work: profile.1,
        unread_profile: profile.0.is_unread(),
    })
}

fn gif_corrupt(e: gif::DecodingError) -> ImageError {
    ImageError::Corrupt(e.to_string())
}

fn gif_header<'b>(bytes: &'b [u8], limits: &Limits) -> Result<GifHeader<'b>, ImageError> {
    let mut options = gif::DecodeOptions::new();
    options.set_color_output(gif::ColorOutput::RGBA);
    let budget = std::num::NonZeroU64::new(limits.max_image_pixels.saturating_mul(4).max(1))
        .unwrap_or(std::num::NonZeroU64::MIN);
    options.set_memory_limit(gif::MemoryLimit::Bytes(budget));
    let mut decoder = options.read_info(Cursor::new(bytes)).map_err(gif_corrupt)?;
    let (width, height) = (u32::from(decoder.width()), u32::from(decoder.height()));
    limits.image_size(width, height)?;
    let frame = decoder
        .next_frame_info()
        .map_err(gif_corrupt)?
        .ok_or_else(|| ImageError::Corrupt("GIF without a frame".to_string()))?;
    let (left, top) = (usize::from(frame.left), usize::from(frame.top));
    let (fw, fh) = (frame.width, frame.height);
    if fw == 0 || fh == 0 {
        return Err(ImageError::Corrupt("GIF frame without pixels".to_string()));
    }
    limits.image_size(u32::from(fw), u32::from(fh))?;
    Ok((
        decoder,
        (width, height, left, top, usize::from(fw), usize::from(fh)),
    ))
}

fn gif_rgba(bytes: &[u8], limits: &Limits) -> Result<(u32, u32, Vec<u8>), ImageError> {
    let (mut decoder, (width, height, left, top, fw, fh)) = gif_header(bytes, limits)?;
    if decoder.buffer_size() != fw * fh * 4 {
        return Err(ImageError::Corrupt(
            "GIF frame buffer of another size".to_string(),
        ));
    }
    let mut buffer = vec![0u8; fw * fh * 4];
    decoder.read_into_buffer(&mut buffer).map_err(gif_corrupt)?;
    let mut canvas = vec![0u8; width as usize * height as usize * 4];
    for (y, row) in buffer.chunks_exact(fw * 4).enumerate() {
        let cy = top + y;
        if cy >= height as usize || left >= width as usize {
            continue;
        }
        let n = fw.min(width as usize - left);
        let at = (cy * width as usize + left) * 4;
        canvas[at..at + n * 4].copy_from_slice(&row[..n * 4]);
    }
    Ok((width, height, canvas))
}

fn webp_profile(decoder: &mut webp::WebPDecoder<Cursor<&[u8]>>) -> (Profile, u64) {
    match decoder.icc_profile() {
        Ok(Some(icc)) => Profile::new(&icc, Pixels::Rgb),
        _ => (Profile::Srgb, 0),
    }
}

fn webp_rgba(bytes: &[u8], limits: &Limits) -> Result<(u32, u32, Vec<u8>), ImageError> {
    let corrupt = |e: webp::DecodingError| ImageError::Corrupt(e.to_string());
    let mut decoder = webp::WebPDecoder::new(Cursor::new(bytes)).map_err(corrupt)?;
    let (width, height) = decoder.dimensions();
    let rgba = limits.image_size(width, height)?;
    decoder.set_memory_limit(usize::try_from(rgba.saturating_mul(2)).unwrap_or(usize::MAX));
    let size = decoder
        .output_buffer_size()
        .ok_or(ImageError::Limit(LimitError::ImageSize { width, height }))?;
    let mut buf = vec![0u8; size];
    decoder.read_image(&mut buf).map_err(corrupt)?;
    let (profile, _) = webp_profile(&mut decoder);
    if decoder.has_alpha() {
        profile.convert(&mut buf);
        return Ok((width, height, buf));
    }
    let mut out = opaque(&buf);
    profile.convert(&mut out);
    Ok((width, height, out))
}

fn opaque(rgb: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(rgb.len() / 3 * 4);
    for [r, g, b] in rgb.as_chunks::<3>().0 {
        out.extend_from_slice(&[*r, *g, *b, 255]);
    }
    out
}

const PNG_SETUP_BYTES: u64 = 64 * 1024;

fn png_working_bytes(row: u64) -> u64 {
    const KIB: u64 = 1024;
    let shift_back = (4 * row).next_multiple_of(64).max(128 * KIB);
    2 * (shift_back + 3 * row + 64 * KIB) + row
}

struct PngPlan<'b> {
    width: u32,
    height: u32,
    rgba: u64,
    reserved: u64,
    gray: bool,
    chunks: Chunks<'b>,
}

impl PngPlan<'_> {
    fn profile(&self) -> (Profile, u64) {
        let pixels = if self.gray { Pixels::Gray } else { Pixels::Rgb };
        self.chunks.profile(pixels)
    }
}

fn png_plan<'b>(bytes: &'b [u8], limits: &Limits) -> Result<PngPlan<'b>, ImageError> {
    let truncated = || ImageError::Corrupt("PNG chunk runs past the end".to_string());
    let be = |at: usize| -> Result<u32, ImageError> {
        let b = bytes.get(at..at + 4).ok_or_else(truncated)?;
        Ok(u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
    };
    let mut at = 8;
    let mut header: Option<(u32, u32, u64)> = None;
    let (mut gray, mut chunks, mut pixels) = (false, Chunks::default(), false);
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
                gray = matches!(data[9], 0 | 4);
                let (width, height) = (be(at + 8)?, be(at + 12)?);
                let bits = u64::from(width) * channels * u64::from(data[8]);
                header = Some((width, height, 1 + bits.div_ceil(8)));
            }
            (_, None) => return Err(ImageError::Corrupt("PNG without IHDR first".to_string())),
            (b"IEND", Some(_)) => break,
            (b"IDAT", Some(_)) => pixels = true,
            (_, Some(_)) => {
                if !pixels {
                    chunks.read(kind, data);
                }
                retained += len as u64;
            }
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
        gray,
        chunks,
    })
}

type PngReader<'b> = png::Reader<Cursor<&'b [u8]>>;

fn png_reader<'b>(
    bytes: &'b [u8],
    limits: &Limits,
) -> Result<(PngReader<'b>, PngPlan<'b>, u64), ImageError> {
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
    let reader = decoder.read_info().map_err(|e| png_error(e, rest))?;
    Ok((reader, plan, rest))
}

fn channels(color: png::ColorType) -> Result<usize, ImageError> {
    match color {
        png::ColorType::Grayscale => Ok(1),
        png::ColorType::GrayscaleAlpha => Ok(2),
        png::ColorType::Rgb => Ok(3),
        png::ColorType::Rgba => Ok(4),
        png::ColorType::Indexed => Err(ImageError::Unsupported),
    }
}

fn rgba_row(row: &[u8], channels: usize, out: &mut [u8]) {
    let pixels = row.chunks_exact(channels);
    for (o, px) in out.as_chunks_mut::<4>().0.iter_mut().zip(pixels) {
        *o = match *px {
            [v] => [v, v, v, 255],
            [v, a] => [v, v, v, a],
            [r, g, b] => [r, g, b, 255],
            [r, g, b, a] => [r, g, b, a],
            _ => unreachable!("chunks_exact yields {channels} samples"),
        };
    }
}

fn png_rgba(bytes: &[u8], limits: &Limits) -> Result<(u32, u32, Vec<u8>), ImageError> {
    let (mut reader, plan, rest) = png_reader(bytes, limits)?;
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
    let channels = channels(info.color_type)?;
    let (profile, _) = plan.profile();
    let stride = info.width as usize * 4;
    let mut rgba = vec![0; stride * info.height as usize];
    let rows = buf.chunks_exact(info.line_size);
    for (out, row) in rgba.chunks_exact_mut(stride).zip(rows) {
        rgba_row(&row[..info.width as usize * channels], channels, out);
        profile.convert(out);
    }
    Ok((info.width, info.height, rgba))
}

struct PngRows<'b> {
    reader: PngReader<'b>,
    size: (u32, u32),
    channels: usize,
    profile: Profile,
    left: u32,
    budget: u64,
}

fn png_rows<'b>(bytes: &'b [u8], limits: &Limits) -> Result<Option<PngRows<'b>>, ImageError> {
    if !bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Ok(None);
    }
    let (reader, plan, budget) = png_reader(bytes, limits)?;
    if reader.info().interlaced {
        return Ok(None);
    }
    Ok(Some(PngRows {
        channels: channels(reader.output_color_type().0)?,
        profile: plan.profile().0,
        reader,
        size: (plan.width, plan.height),
        left: plan.height,
        budget,
    }))
}

impl Rows for PngRows<'_> {
    fn size(&self) -> (u32, u32) {
        self.size
    }

    fn next(&mut self, out: &mut [u8]) -> Result<(), ImageError> {
        let budget = self.budget;
        let read = self.reader.next_row().map_err(|e| png_error(e, budget))?;
        if let Some(row) = read {
            rgba_row(row.data(), self.channels, out);
            self.profile.convert(out);
            premultiply(out);
        }
        self.left = self.left.saturating_sub(1);
        if self.left == 0 {
            self.reader.next_row().map_err(|e| png_error(e, budget))?;
        }
        Ok(())
    }
}

fn png_error(e: png::DecodingError, budget: u64) -> ImageError {
    match e {
        png::DecodingError::LimitsExceeded => {
            ImageError::Limit(LimitError::DecoderBytes { max: budget })
        }
        e => ImageError::Corrupt(e.to_string()),
    }
}

fn jpeg_corrupt(e: zune_jpeg::errors::DecodeErrors) -> ImageError {
    ImageError::Corrupt(format!("{e:?}"))
}

fn jpeg_header<'b>(
    bytes: &'b [u8],
    thirds: Option<&'b Thirds>,
    limits: &Limits,
) -> Result<JpegHeader<'b>, ImageError> {
    let bytes = thirds.map_or(bytes, |thirds| &thirds.jpeg);
    let options = DecoderOptions::default()
        .set_max_width(usize::from(u16::MAX))
        .set_max_height(usize::from(u16::MAX))
        .jpeg_set_out_colorspace(ColorSpace::RGBA);
    let mut decoder = JpegDecoder::new_with_options(Cursor::new(bytes), options);
    decoder.decode_headers().map_err(jpeg_corrupt)?;
    let info = decoder
        .info()
        .ok_or_else(|| ImageError::Corrupt("JPEG header without a frame".to_string()))?;
    let coded = (u32::from(info.width), u32::from(info.height));
    if thirds.is_some_and(|thirds| thirds.coded != coded) {
        return Err(ImageError::Corrupt("JPEG with two frames".to_string()));
    }
    let (width, height) = thirds.map_or(coded, |thirds| thirds.size);
    limits.image_size(width, height)?;
    Ok((decoder, width, height))
}

fn jpeg_profile(decoder: &JpegDecoder<Cursor<&[u8]>>) -> (Profile, u64) {
    let pixels = match decoder.input_colorspace() {
        Some(ColorSpace::Luma) => Pixels::Gray,
        Some(ColorSpace::CMYK | ColorSpace::YCCK) => Pixels::Cmyk,
        _ => Pixels::Rgb,
    };
    match decoder.icc_profile() {
        Some(icc) => Profile::new(&icc, pixels),
        None => (Profile::Srgb, 0),
    }
}

pub(crate) fn may_have_pixels(bytes: &[u8]) -> bool {
    let brand = bytes.get(4..12).unwrap_or_default();
    let starts: [&[u8]; 3] = [b"BM", &[0, 0, 1, 0], &[0, 0, 2, 0]];
    let png = bytes.starts_with(b"\x89PNG\r\n\x1a\n");
    png && bytes.windows(4).any(|chunk| chunk == b"IDAT")
        || brand == b"ftypavif"
        || brand == b"ftypavis"
        || starts.iter().any(|s| bytes.starts_with(s))
}

fn is_jpeg(bytes: &[u8]) -> bool {
    bytes.starts_with(&[0xff, 0xd8, 0xff])
}

fn jpeg_scale(
    decoder: &mut JpegDecoder<Cursor<&[u8]>>,
    (width, height): (u32, u32),
    level: (u32, u32),
) -> Option<JpegScale> {
    let planes = decoder.raw_output().layout()?;
    let across = planes.iter().map(|p| p.horizontal_sampling_factor).max()?;
    let down = planes.iter().map(|p| p.vertical_sampling_factor).max()?;
    let blocks = |side: u32, factor: usize| (side as usize).is_multiple_of(8 * factor);
    let level = (level.0 as usize, level.1 as usize);
    let fits = |&scale: &JpegScale| {
        blocks(width, across)
            && blocks(height, down)
            && decoder.scaled_dimensions(scale) == Some(level)
    };
    let scales = [JpegScale::Half, JpegScale::Quarter, JpegScale::Eighth];
    scales.into_iter().find(fits)
}

fn jpeg_at(
    bytes: &[u8],
    limits: &Limits,
    level: impl FnOnce((u32, u32)) -> Option<(u32, u32)>,
) -> Result<Bitmap, ImageError> {
    let thirds = Thirds::of(bytes);
    let (mut decoder, width, height) = jpeg_header(bytes, thirds.as_ref(), limits)?;
    let whole = (width, height);
    let arrived = Arrived::of(bytes, whole);
    let read = arrived
        .as_ref()
        .map_or(bytes.into(), |arrived| arrived.read(bytes));
    if read.as_ref() != bytes {
        (decoder, _, _) = jpeg_header(&read, thirds.as_ref(), limits)?;
    }
    let bytes = thirds.as_ref().map_or(&*read, |thirds| &thirds.jpeg);
    let smaller = level(whole).and_then(|to| {
        let (whole, level) = match thirds {
            Some(_) => (Thirds::turned(whole)?, Thirds::turned(to)?),
            None => (whole, to),
        };
        Some((to, jpeg_scale(&mut decoder, whole, level)?))
    });
    let (width, height) = smaller.map_or(whole, |(level, _)| level);
    let (profile, _) = jpeg_profile(&decoder);
    let colors = match decoder.input_colorspace() {
        Some(ColorSpace::RGB) => ColorSpace::RGB,
        Some(ColorSpace::CMYK | ColorSpace::YCCK) => ColorSpace::CMYK,
        _ if thirds.is_some() => ColorSpace::YCbCr,
        _ => ColorSpace::RGBA,
    };
    if colors != ColorSpace::RGBA || smaller.is_some() {
        let options = decoder.options().jpeg_set_out_colorspace(colors);
        let options = options.jpeg_set_scale(smaller.map(|(_, scale)| scale));
        decoder = JpegDecoder::new_with_options(Cursor::new(bytes), options);
    }
    let mut rgba = decoder.decode().map_err(jpeg_corrupt)?;
    let block = 8 / smaller.map_or(1, |(_, scale)| scale.denominator() as u32);
    if let Some(thirds) = &thirds {
        let sorted = thirds.sorted(&rgba, (width, height), block);
        rgba = sorted.ok_or_else(|| ImageError::Corrupt("JPEG without its blocks".to_string()))?;
    }
    match colors {
        ColorSpace::YCbCr => mix_light(&mut rgba),
        ColorSpace::RGB if thirds.is_none() => rgba = opaque(&rgba),
        ColorSpace::CMYK => mix_inks(&mut rgba),
        _ => {}
    }
    if rgba.len() != width as usize * height as usize * 4 {
        return Err(ImageError::Corrupt(format!(
            "JPEG decoded to {} bytes for {width} by {height} px",
            rgba.len()
        )));
    }
    profile.convert(&mut rgba);
    if let Some(arrived) = arrived {
        let rows = arrived.rows(block).min(height);
        rgba[rows as usize * width as usize * 4..].fill(0);
    }
    Ok(Bitmap {
        width,
        height,
        premultiplied: premultiplied(rgba),
        turn: Turn::of(bytes),
        whole: smaller.map(|_| whole),
    })
}

fn mix_inks(cmyk: &mut [u8]) {
    for [c, m, y, k] in cmyk.as_chunks_mut::<4>().0 {
        for ink in [c, m, y] {
            *ink = (u16::from(*ink) * u16::from(*k) / 255) as u8;
        }
        *k = 255;
    }
}

fn premultiplied(mut rgba: Vec<u8>) -> Vec<u8> {
    premultiply(&mut rgba);
    rgba
}

fn premultiply(rgba: &mut [u8]) {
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
}

pub(crate) fn mip_size(size: (u32, u32), target: (u32, u32)) -> (u32, u32) {
    (1..u32::BITS)
        .map(|level| (size.0.div_ceil(1 << level), size.1.div_ceil(1 << level)))
        .take_while(|&(w, h)| w >= target.0 && h >= target.1)
        .last()
        .unwrap_or(size)
}

pub fn mip(bitmap: Bitmap, width: u32, height: u32) -> Bitmap {
    let turn = bitmap.turn;
    let level = mip_size((bitmap.width, bitmap.height), turn.size((width, height)));
    if level == (bitmap.width, bitmap.height) {
        return bitmap;
    }
    let level = collect(reduced(Box::new(Whole::new(&bitmap)), level)).unwrap_or_default();
    level.level_of(bitmap.whole(), turn)
}

fn halved<'a>(rows: Box<dyn Rows + 'a>, times: u32) -> Box<dyn Rows + 'a> {
    (0..times).fold(rows, |rows, _| Box::new(Halved::new(rows)))
}

fn reduced<'a>(rows: Box<dyn Rows + 'a>, level: (u32, u32)) -> Box<dyn Rows + 'a> {
    let area = |(w, h): (u32, u32)| u64::from(w) * u64::from(h);
    let ratio = area(rows.size()) / area(level).max(1);
    let rows = halved(rows, ratio.max(1).ilog2() / 2);
    if rows.size() == level {
        return rows;
    }
    let taps = level_taps(rows.size(), level);
    Box::new(Scaled::new(rows, taps, blend_level))
}

pub(super) fn half(bitmap: &Bitmap) -> Bitmap {
    collect(Halved::new(Whole::new(bitmap))).unwrap_or_default()
}

fn read<T>(
    bytes: &[u8],
    media: &Limits,
    level: impl FnOnce((u32, u32)) -> Option<(u32, u32)>,
    then: impl FnOnce((u32, u32), Box<dyn Rows + '_>) -> Result<T, ImageError>,
) -> Result<T, ImageError> {
    media.image_bytes(bytes.len())?;
    if let Some(rows) = png_rows(bytes, media)? {
        return then(rows.size(), Box::new(rows));
    }
    let bitmap = if is_jpeg(bytes) {
        jpeg_at(bytes, media, level)?
    } else {
        decode_media(bytes, media)?
    };
    then(bitmap.whole(), Box::new(Whole::new(&bitmap)))
}

pub(crate) fn decode_scaled(
    bytes: &[u8],
    level: (u32, u32),
    size: (u32, u32),
    limits: &Limits,
) -> Result<Bitmap, ImageError> {
    let turn = Turn::of(bytes);
    let to = turn.size(level);
    read(
        bytes,
        &limits.media(),
        |_| Some(to),
        |whole, rows| {
            let rows = reduced(rows, to);
            if size != level && turn == Turn::default() {
                return packed(Scaled::new(rows, taps(whole, level, size), blend));
            }
            let drawn = collect(rows)?.level_of(whole, turn);
            if size == level {
                return Ok(drawn);
            }
            let onto = [0.0, 0.0, size.0 as f32, size.1 as f32];
            packed(Turned::new(Upright::new(&drawn, onto, size)))
        },
    )
}

#[derive(Clone, Copy)]
pub(crate) struct Part {
    pub left: u32,
    pub top: u32,
    pub right: u32,
    pub bottom: u32,
}

impl Part {
    pub fn size(&self) -> (u32, u32) {
        (self.right - self.left, self.bottom - self.top)
    }
}

#[derive(Clone, Copy)]
pub(crate) enum Detail {
    Level((u32, u32)),
    Halves(u32),
}

pub(crate) fn decode_part(
    bytes: &[u8],
    part: Part,
    detail: Detail,
    media: &Limits,
) -> Result<Bitmap, ImageError> {
    let level = |whole| match detail {
        Detail::Level(level) if part.size() == whole => Some(level),
        _ => None,
    };
    read(bytes, media, level, |whole, mut rows| {
        if part.size() != whole {
            rows = Box::new(Cut::new(rows, part));
        }
        collect(match detail {
            Detail::Level(level) => reduced(rows, level),
            Detail::Halves(times) => halved(rows, times),
        })
    })
}

pub(crate) fn floor(v: f32) -> f32 {
    if v.abs() >= (1 << f32::MANTISSA_DIGITS) as f32 {
        return v;
    }
    let near = v as i32 as f32;
    near - f32::from(u8::from(near > v))
}

pub(crate) fn bilinear(
    texel: impl Fn(u32, u32) -> [u8; 4],
    (column, x): (impl Fn(f32) -> u32, f32),
    (row, y): (impl Fn(f32) -> u32, f32),
) -> [f32; 4] {
    let past = |v: f32| v - 0.5 - floor(v - 0.5);
    let (left, right, across) = (column(x - 0.5), column(x + 0.5), past(x));
    let mixed = |row| {
        let (a, b) = (texel(left, row), texel(right, row));
        [0, 1, 2, 3].map(|k| f32::from(a[k]) + (f32::from(b[k]) - f32::from(a[k])) * across)
    };
    let (a, b) = (mixed(row(y - 0.5)), mixed(row(y + 0.5)));
    [0, 1, 2, 3].map(|k| a[k] + (b[k] - a[k]) * past(y))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flat(width: u32, height: u32, row: impl Fn(u32) -> [u8; 4]) -> Bitmap {
        Bitmap {
            width,
            height,
            premultiplied: (0..height)
                .flat_map(|_| (0..width).flat_map(&row))
                .collect(),
            ..Bitmap::default()
        }
    }

    #[test]
    fn mip_keeps_the_smallest_half_level_that_still_covers_the_drawn_size() {
        let sizes = |w, h, dw, dh| {
            let m = mip(flat(w, h, |_| [9, 9, 9, 255]), dw, dh);
            (m.width, m.height)
        };
        assert_eq!(sizes(64, 64, 40, 40), (64, 64));
        assert_eq!(sizes(4000, 4000, 1520, 1520), (2000, 2000));
        assert_eq!(sizes(4000, 4000, 900, 900), (1000, 1000));
        assert_eq!(sizes(1200, 240, 908, 182), (1200, 240));
        assert_eq!(sizes(75, 75, 28, 28), (38, 38));
        assert_eq!(sizes(75, 75, 38, 38), (38, 38));
        assert_eq!(sizes(75, 75, 39, 39), (75, 75));
        assert_eq!(sizes(900, 3, 100, 1), (113, 1));
        assert_eq!(sizes(3, 3, 1, 1), (1, 1));
        assert_eq!(sizes(3, 3, 0, 0), (1, 1));
    }

    #[test]
    fn a_level_of_an_odd_image_has_the_pixels_of_chromium() {
        for ([w, h, across, down], captured) in [
            (
                [5, 5, 3, 3],
                &[55, 148, 100, 82, 176, 185, 194, 118, 128][..],
            ),
            ([9, 7, 3, 2], &[112, 128, 130, 97, 89, 107]),
            ([13, 1, 2, 1], &[99, 105]),
            ([1, 11, 1, 3], &[76, 29, 67]),
            ([6, 5, 3, 3], &[73, 117, 161, 66, 128, 190, 186, 138, 90]),
            ([21, 3, 3, 1], &[118, 113, 118]),
        ] {
            let gray = |x: u32, y: u32| ((x * 97 + y * 57 + x * y * 31) % 256) as u8;
            let source = Bitmap {
                width: w,
                height: h,
                premultiplied: (0..h)
                    .flat_map(|y| (0..w).map(move |x| gray(x, y)))
                    .flat_map(|g| [g, g, g, 255])
                    .collect(),
                ..Bitmap::default()
            };
            let m = mip(source, across, down);
            assert_eq!((m.width, m.height), (across, down));
            let drawn: Vec<u8> = m.premultiplied.iter().step_by(4).copied().collect();
            assert_eq!(drawn, captured, "{w} x {h}");
        }
    }

    #[test]
    fn a_gif_frame_without_pixels_is_corrupt() {
        for (width, height) in [(0, 0), (2, 0)] {
            let mut bytes = Vec::new();
            {
                let mut encoder =
                    gif::Encoder::new(&mut bytes, 2, 2, &[0, 0, 0, 255, 255, 255]).unwrap();
                let frame = gif::Frame {
                    width,
                    height,
                    interlaced: true,
                    ..gif::Frame::default()
                };
                encoder.write_frame(&frame).unwrap();
            }
            assert!(matches!(
                decode_media(&bytes, &Limits::default()),
                Err(ImageError::Corrupt(_))
            ));
        }
    }

    #[test]
    fn an_odd_side_halves_with_weights_one_two_one() {
        let m = half(&flat(3, 2, |x| [[0, 40, 0][x as usize], 0, 0, 255]));
        assert_eq!((m.width, m.height), (1, 1));
        assert_eq!(m.premultiplied, [20, 0, 0, 255]);
        let even = mip(
            flat(4, 2, |x| [[0, 10, 21, 30][x as usize], 0, 0, 255]),
            2,
            1,
        );
        assert_eq!(even.premultiplied, [5, 0, 0, 255, 25, 0, 0, 255]);
    }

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
