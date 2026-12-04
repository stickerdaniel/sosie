use sosie_core::github::{MarkdownError, Options, Origin};
use sosie_core::{
    chart as bars, encode, rasterize, Chart, ChartError, EncodeError, FontError, Fonts, Limits,
    Pack, RenderError,
};
use sosie_resolve::draw::{self, DrawError};
use sosie_resolve::Resolved;
use std::cell::RefCell;
use std::collections::HashMap;
use std::fmt::Display;
use std::rc::Rc;
use wasm_bindgen::prelude::*;

#[path = "../../sosie-cli/src/input.rs"]
mod input;

const DPR: f32 = 2.0;

#[wasm_bindgen]
#[derive(Clone, Copy)]
pub enum Theme {
    Light,
    Dark,
}

#[wasm_bindgen]
#[derive(Clone, Copy)]
pub enum Format {
    Png,
    Webp,
}

#[wasm_bindgen(getter_with_clone)]
pub struct SosieError {
    pub code: String,
    pub message: String,
}

impl SosieError {
    fn new(code: &str, message: impl Display) -> SosieError {
        SosieError {
            code: code.to_string(),
            message: message.to_string(),
        }
    }
}

impl From<Theme> for sosie_core::Theme {
    fn from(theme: Theme) -> Self {
        match theme {
            Theme::Light => sosie_core::Theme::Light,
            Theme::Dark => sosie_core::Theme::Dark,
        }
    }
}

impl From<Format> for sosie_core::Format {
    fn from(format: Format) -> Self {
        match format {
            Format::Png => sosie_core::Format::Png,
            Format::Webp => sosie_core::Format::Webp,
        }
    }
}

thread_local! {
    static PACKS: RefCell<HashMap<Pack, &'static [u8]>> = RefCell::new(HashMap::new());
    static SETS: RefCell<HashMap<Vec<Pack>, Rc<Fonts>>> = RefCell::new(HashMap::new());
}

fn limits() -> Limits {
    Limits {
        max_height_px: 16_384,
        max_pixels: 24_000_000,
        max_image_side: 1_024,
        ..Limits::default()
    }
}

fn file(pack: Pack) -> Option<&'static str> {
    match pack {
        Pack::Core => None,
        Pack::Emoji => Some("NotoColorEmoji.ttf"),
        Pack::Cjk => Some("NotoSansCJK-Regular.ttc"),
        Pack::Arabic => Some("NotoSansArabic-Regular.ttf"),
        Pack::Hebrew => Some("NotoSansHebrew-Regular.ttf"),
    }
}

fn parse(json: &[u8]) -> Result<Resolved, SosieError> {
    Resolved::parse(json).map_err(|e| SosieError::new(e.code(), e))
}

fn drawn(e: DrawError) -> SosieError {
    let code = match &e {
        DrawError::Limit(l) => l.code(),
        DrawError::Layout(l) => MarkdownError::Layout(*l).code(),
        DrawError::AvatarEncoding(m) => m.code(),
        DrawError::AvatarImage(i) => i.code(),
        DrawError::Time { .. } | DrawError::MixedOrigins => "invalid-input",
    };
    SosieError::new(code, e)
}

fn rastered(e: RenderError) -> SosieError {
    match e {
        RenderError::Limit(l) => SosieError::new(l.code(), l),
        e => SosieError::new("invalid-input", e),
    }
}

fn encoded(e: EncodeError) -> SosieError {
    match e {
        EncodeError::TooLarge { .. } => SosieError::new("output-too-large", e),
        e => SosieError::new("encode-failed", e),
    }
}

fn charted(e: ChartError) -> SosieError {
    match e {
        ChartError::Width { .. } => SosieError::new("width-out-of-range", e),
        ChartError::Size(l) => SosieError::new(l.code(), e),
        e => SosieError::new("invalid-input", e),
    }
}

fn font_error(e: FontError) -> SosieError {
    match e {
        FontError::Unknown { .. } => SosieError::new("font-unknown", e),
        FontError::Invalid(_) => SosieError::new("font-invalid", e),
    }
}

fn fonts_for(packs: Vec<Pack>) -> Result<Rc<Fonts>, SosieError> {
    if let Some(fonts) = SETS.with_borrow(|sets| sets.get(&packs).cloned()) {
        return Ok(fonts);
    }
    let files = PACKS.with_borrow(|loaded| {
        let missing: Vec<_> = packs
            .iter()
            .filter(|p| !loaded.contains_key(p))
            .filter_map(|p| file(*p))
            .collect();
        if missing.is_empty() {
            Ok(packs
                .iter()
                .filter_map(|p| loaded.get(p).copied())
                .collect::<Vec<_>>())
        } else {
            Err(SosieError::new(
                "pack-missing",
                format_args!("register {} first", missing.join(", ")),
            ))
        }
    })?;
    let mut fonts = Fonts::new();
    for bytes in files {
        fonts.register_static(bytes).map_err(font_error)?;
    }
    let fonts = Rc::new(fonts);
    SETS.with_borrow_mut(|sets| sets.insert(packs, Rc::clone(&fonts)));
    Ok(fonts)
}

fn needed(resolved: &Resolved) -> Result<Vec<Pack>, SosieError> {
    let text = draw::text(resolved, &limits()).map_err(drawn)?;
    Ok(Pack::needed_by(&text))
}

#[wasm_bindgen]
pub fn text(resolved: &[u8]) -> Result<String, SosieError> {
    draw::text(&parse(resolved)?, &limits()).map_err(drawn)
}

#[wasm_bindgen]
pub fn packs(resolved: &[u8]) -> Result<Vec<String>, SosieError> {
    Ok(needed(&parse(resolved)?)?
        .into_iter()
        .filter_map(file)
        .map(String::from)
        .collect())
}

#[wasm_bindgen]
pub fn register_font(bytes: Vec<u8>) -> Result<(), SosieError> {
    let pack = Fonts::new().register(bytes.clone()).map_err(font_error)?;
    PACKS.with_borrow_mut(|loaded| {
        loaded.entry(pack).or_insert_with(|| Vec::leak(bytes));
    });
    Ok(())
}

#[wasm_bindgen]
pub fn render(
    resolved: &[u8],
    theme: Theme,
    format: Format,
    width: f32,
) -> Result<Vec<u8>, SosieError> {
    let resolved = parse(resolved)?;
    let fonts = fonts_for(needed(&resolved)?)?;
    let opts = Options {
        width,
        dpr: DPR,
        font_scale: 1.0,
        page_y: 0.0,
        theme: theme.into(),
        limits: limits(),
        origin: Origin::Posted,
    };
    let layout = draw::layout(&resolved, &fonts, &opts).map_err(drawn)?;
    let pixmap = rasterize(&fonts, &layout.list, DPR, &opts.limits).map_err(rastered)?;
    encode(&pixmap, format.into()).map_err(encoded)
}

#[wasm_bindgen]
pub fn chart(
    metrics: &[u8],
    theme: Theme,
    format: Format,
    width: u32,
) -> Result<Vec<u8>, SosieError> {
    let input = input::parse(metrics).map_err(|why| SosieError::new("invalid-input", why))?;
    let chart = Chart::new(input.title, input.metrics).map_err(charted)?;
    let fonts = Fonts::new();
    let drawn = bars::render(&fonts, &chart, theme.into(), width).map_err(charted)?;
    let pixmap = rasterize(&fonts, &drawn.list, DPR, &limits()).map_err(rastered)?;
    encode(&pixmap, format.into()).map_err(encoded)
}
