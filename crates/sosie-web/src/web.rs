use crate::replay::{Refusal, Replay, Step as Next};
use sosie_core::github::{MarkdownError, Options, Origin};
use sosie_core::{
    chart as bars, encode, rasterize, Chart, ChartError, EncodeError, FontError, Fonts, Limits,
    Pack, RenderError,
};
use sosie_resolve::draw::{self, DrawError, Finding};
use sosie_resolve::{Method, Rate, Resolved, Response};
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
    #[wasm_bindgen(js_name = waitSeconds)]
    pub wait_seconds: Option<u32>,
    pub remaining: Option<u32>,
    pub reset: Option<u32>,
}

impl SosieError {
    fn new(code: &str, message: impl Display) -> SosieError {
        SosieError {
            code: code.to_string(),
            message: message.to_string(),
            wait_seconds: None,
            remaining: None,
            reset: None,
        }
    }
}

#[wasm_bindgen]
impl SosieError {
    #[wasm_bindgen(js_name = rateLimited)]
    pub fn rate_limited(remaining: u32, reset: u32, wait_seconds: u32) -> SosieError {
        SosieError {
            wait_seconds: Some(wait_seconds),
            remaining: Some(remaining),
            reset: Some(reset),
            ..SosieError::new(
                "rate-limited",
                format_args!("rate-limited: GitHub allows {remaining} more API calls from this address until {reset}, too few for this link; retry in {wait_seconds} s"),
            )
        }
    }
}

impl From<Refusal> for SosieError {
    fn from(r: Refusal) -> Self {
        SosieError {
            code: r.code,
            message: r.message,
            wait_seconds: r.wait_seconds,
            remaining: r.remaining,
            reset: r.reset,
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

#[wasm_bindgen(typescript_custom_section)]
const WARNING_TYPES: &str = r#"
export interface Warning {
  code: string;
  element: string;
  impact: "loss" | "info";
  origin: "resolve" | "render";
}
"#;

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = JSON, js_name = parse)]
    fn json_parse(text: &str) -> JsValue;
}

#[wasm_bindgen]
pub struct Rendered {
    bytes: Vec<u8>,
    warnings: String,
}

#[wasm_bindgen]
impl Rendered {
    #[wasm_bindgen(getter)]
    pub fn bytes(&self) -> Vec<u8> {
        self.bytes.clone()
    }

    #[wasm_bindgen(getter, unchecked_return_type = "Warning[]")]
    pub fn warnings(&self) -> JsValue {
        json_parse(&self.warnings)
    }
}

fn warnings_json(found: &[Finding]) -> String {
    serde_json::Value::Array(
        found
            .iter()
            .map(|f| {
                serde_json::json!({
                    "code": f.code.as_str(),
                    "element": f.element,
                    "impact": f.impact().as_str(),
                    "origin": f.origin.as_str(),
                })
            })
            .collect(),
    )
    .to_string()
}

#[wasm_bindgen]
pub fn render(
    resolved: &[u8],
    theme: Theme,
    format: Format,
    width: f32,
) -> Result<Rendered, SosieError> {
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
    Ok(Rendered {
        bytes: encode(&pixmap, format.into()).map_err(encoded)?,
        warnings: warnings_json(&draw::findings(&resolved, [&layout.report])),
    })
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

#[wasm_bindgen(typescript_custom_section)]
const INIT_TYPES: &str = r#"
export interface AnswerInit {
  status: number;
  body: Uint8Array;
  rateRemaining: string | null;
  rateReset: string | null;
  retryAfter: string | null;
  ms: number;
}
export interface FailInit {
  code: string;
  message: string;
  ms: number;
}
"#;

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(typescript_type = "AnswerInit")]
    pub type AnswerInit;
    #[wasm_bindgen(method, getter)]
    fn status(this: &AnswerInit) -> u16;
    #[wasm_bindgen(method, getter)]
    fn body(this: &AnswerInit) -> Vec<u8>;
    #[wasm_bindgen(method, getter, js_name = rateRemaining)]
    fn rate_remaining(this: &AnswerInit) -> Option<String>;
    #[wasm_bindgen(method, getter, js_name = rateReset)]
    fn rate_reset(this: &AnswerInit) -> Option<String>;
    #[wasm_bindgen(method, getter, js_name = retryAfter)]
    fn retry_after(this: &AnswerInit) -> Option<String>;
    #[wasm_bindgen(method, getter)]
    fn ms(this: &AnswerInit) -> f64;

    #[wasm_bindgen(typescript_type = "FailInit")]
    pub type FailInit;
    #[wasm_bindgen(method, getter)]
    fn code(this: &FailInit) -> String;
    #[wasm_bindgen(method, getter)]
    fn message(this: &FailInit) -> String;
    #[wasm_bindgen(method, getter)]
    fn ms(this: &FailInit) -> f64;
}

#[wasm_bindgen(getter_with_clone)]
#[derive(Clone)]
pub struct Need {
    pub method: String,
    pub url: String,
    pub accept: String,
    pub body: Option<String>,
}

#[wasm_bindgen(getter_with_clone)]
pub struct Step {
    pub need: Option<Need>,
    pub done: Option<String>,
}

#[wasm_bindgen]
pub struct Resolve {
    replay: Replay,
}

fn millis(ms: f64) -> u64 {
    if ms.is_finite() && ms > 0.0 {
        ms as u64
    } else {
        0
    }
}

fn header(value: Option<String>) -> Option<u64> {
    value.as_deref().and_then(Rate::header)
}

#[wasm_bindgen]
impl Resolve {
    pub fn link(url: &str, now_ms: f64) -> Result<Resolve, SosieError> {
        Ok(Resolve {
            replay: Replay::link(url, millis(now_ms))?,
        })
    }

    #[wasm_bindgen(getter)]
    pub fn budget(&self) -> Option<u32> {
        self.replay.budget()
    }

    pub fn step(&mut self) -> Result<Step, SosieError> {
        Ok(match self.replay.step()? {
            Next::Need(request) => Step {
                need: Some(Need {
                    method: match request.method {
                        Method::Get => "GET",
                        Method::Post => "POST",
                    }
                    .to_string(),
                    url: request.url,
                    accept: request.accept.media_type().to_string(),
                    body: request
                        .body
                        .map(|b| String::from_utf8_lossy(&b).into_owned()),
                }),
                done: None,
            },
            Next::Done(json) => Step {
                need: None,
                done: Some(json),
            },
        })
    }

    pub fn answer(&mut self, init: AnswerInit) -> Result<(), SosieError> {
        let response = Response {
            status: init.status(),
            body: init.body(),
            rate: Rate {
                remaining: header(init.rate_remaining()),
                reset: header(init.rate_reset()),
                retry_after: header(init.retry_after()),
            },
        };
        Ok(self.replay.answer(response, millis(init.ms()))?)
    }

    pub fn fail(&mut self, init: FailInit) -> Result<(), SosieError> {
        Ok(self
            .replay
            .fail(&init.code(), init.message(), millis(init.ms()))?)
    }
}

#[cfg(feature = "replay-test")]
#[wasm_bindgen]
impl Resolve {
    pub fn spec(bytes: &[u8], now_ms: f64) -> Result<Resolve, SosieError> {
        Ok(Resolve {
            replay: Replay::spec(bytes, millis(now_ms))?,
        })
    }

    pub fn calls(count: u32, now_ms: f64) -> Resolve {
        Resolve {
            replay: Replay::new(crate::replay::Input::Calls(count), millis(now_ms)),
        }
    }
}
