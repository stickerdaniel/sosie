use crate::linebreak::{Dictionary, Language};
use harfrust::{Font, ShaperFont};
use sha2::{Digest, Sha256};
use skrifa::bitmap::BitmapStrikes;
use skrifa::raw::TableProvider;
use skrifa::{FontRef, Tag};
use std::borrow::Cow;
use std::fmt;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;

mod cjk_only;
mod emoji_cjk;
mod emoji_only;
mod script_cover;

const COMBINING_DIACRITICS: std::ops::RangeInclusive<char> = '\u{300}'..='\u{36f}';

pub type FaceId = u16;
pub(crate) const EMBEDDED: FaceId = FaceId::MAX - 3;

const SYNTHETIC_BOLD: FaceId = 1 << 15;
const SYNTHETIC_SLANT: FaceId = 1 << 14;

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct Synthetic(FaceId);

impl Synthetic {
    pub(crate) fn of(id: FaceId) -> Synthetic {
        Synthetic(id & (SYNTHETIC_BOLD | SYNTHETIC_SLANT))
    }

    pub(crate) fn is_bold(self) -> bool {
        self.0 & SYNTHETIC_BOLD != 0
    }

    pub(crate) fn outline(self, size: f32) -> f32 {
        if self.is_bold() {
            fake_bold(size)
        } else {
            0.0
        }
    }

    pub(crate) fn slant(self) -> f32 {
        if self.0 & SYNTHETIC_SLANT == 0 {
            0.0
        } else {
            0.25
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Pack {
    Core,
    Emoji,
    Cjk,
    Arabic,
    Hebrew,
    SansItalic,
    SansBoldItalic,
    MonoItalic,
    MonoBoldItalic,
    ThaiWords,
    LaoWords,
    KhmerWords,
    BurmeseWords,
    Armenian,
    Bengali,
    Devanagari,
    Georgian,
    Khmer,
    Lao,
    Tamil,
    Thai,
}

impl Pack {
    pub const LAZY: [Pack; 20] = [
        Pack::Emoji,
        Pack::Cjk,
        Pack::Arabic,
        Pack::Hebrew,
        Pack::SansItalic,
        Pack::SansBoldItalic,
        Pack::MonoItalic,
        Pack::MonoBoldItalic,
        Pack::ThaiWords,
        Pack::LaoWords,
        Pack::KhmerWords,
        Pack::BurmeseWords,
        Pack::Armenian,
        Pack::Bengali,
        Pack::Devanagari,
        Pack::Georgian,
        Pack::Khmer,
        Pack::Lao,
        Pack::Tamil,
        Pack::Thai,
    ];
    pub const SANS_ITALIC: [Pack; 2] = [Pack::SansItalic, Pack::SansBoldItalic];
    pub const MONO_ITALIC: [Pack; 2] = [Pack::MonoItalic, Pack::MonoBoldItalic];

    pub fn asset(self) -> Option<&'static str> {
        match self {
            Pack::Core => None,
            Pack::Emoji => Some("assets/fonts/NotoColorEmoji.ttf"),
            Pack::Cjk => Some("assets/fonts/NotoSansCJK-Regular.ttc"),
            Pack::Arabic => Some("assets/fonts/NotoSansArabic-Regular.ttf"),
            Pack::Hebrew => Some("assets/fonts/NotoSansHebrew-Regular.ttf"),
            Pack::SansItalic => Some("assets/fonts/NotoSans-Italic.ttf"),
            Pack::SansBoldItalic => Some("assets/fonts/NotoSans-BoldItalic.ttf"),
            Pack::MonoItalic => Some("assets/fonts/LiberationMono-Italic.ttf"),
            Pack::MonoBoldItalic => Some("assets/fonts/LiberationMono-BoldItalic.ttf"),
            Pack::ThaiWords => Some("assets/chromium/icu/thaidict.dict"),
            Pack::LaoWords => Some("assets/chromium/icu/laodict.dict"),
            Pack::KhmerWords => Some("assets/chromium/icu/khmerdict.dict"),
            Pack::BurmeseWords => Some("assets/chromium/icu/burmesedict.dict"),
            Pack::Armenian => Some("assets/fonts/NotoSansArmenian-Regular.ttf"),
            Pack::Bengali => Some("assets/fonts/NotoSansBengali-Regular.ttf"),
            Pack::Devanagari => Some("assets/fonts/NotoSansDevanagari-Regular.ttf"),
            Pack::Georgian => Some("assets/fonts/NotoSansGeorgian-Regular.ttf"),
            Pack::Khmer => Some("assets/fonts/NotoSansKhmer-Regular.ttf"),
            Pack::Lao => Some("assets/fonts/NotoSansLao-Regular.ttf"),
            Pack::Tamil => Some("assets/fonts/NotoSansTamil-Regular.ttf"),
            Pack::Thai => Some("assets/fonts/NotoSansThai-Regular.ttf"),
        }
    }

    pub fn file(self) -> Option<&'static str> {
        self.asset().and_then(|path| path.rsplit('/').next())
    }

    pub fn needed_by(text: &str) -> Vec<Pack> {
        Pack::needed_by_resolved(text, &crate::script::resolve(text))
    }

    fn needed_by_resolved(text: &str, resolved: &[u16]) -> Vec<Pack> {
        use icu_properties::props::Script;
        use icu_properties::CodePointMapData;
        let scripts = CodePointMapData::<Script>::new();
        let mut found = [false; Pack::LAZY.len()];
        let mut need = |pack: Pack| {
            if let Some(i) = Pack::LAZY.iter().position(|&p| p == pack) {
                found[i] = true;
            }
        };
        let mut bounds = crate::linebreak::grapheme_boundaries(text);
        let inner = bounds.windows(2).flat_map(|w| {
            let (cluster, scripts) = (&text[w[0]..w[1]], &resolved[w[0]..w[1]]);
            let cuts = emoji_cuts(cluster).into_iter();
            cuts.chain(script_cuts(cluster, scripts))
                .map(move |cut| w[0] + cut)
        });
        let inner: Vec<usize> = inner.collect();
        if !inner.is_empty() {
            bounds.extend(inner);
            bounds.sort_unstable();
            bounds.dedup();
        }
        for (start, cluster) in bounds.windows(2).map(|w| (w[0], &text[w[0]..w[1]])) {
            if is_marked_cjk_symbol(cluster) {
                need(Pack::Cjk);
            }
            let emoji = std::cell::LazyCell::new(|| emoji_prefix(cluster).is_some());
            for (offset, c) in cluster.char_indices() {
                if let Some(pack) = script_pack(c, ScriptFace::of(resolved[start + offset]))
                    .filter(|_| !is_default_ignorable(c))
                {
                    need(pack);
                }
                let arabic = |script| script == Script::Arabic;
                if resolved[start + offset] == ARABIC || crate::script::extensions(c).any(arabic) {
                    need(Pack::Arabic);
                }
                match Language::of(c) {
                    Some(Language::Thai) => need(Pack::ThaiWords),
                    Some(Language::Lao) => need(Pack::LaoWords),
                    Some(Language::Khmer) => need(Pack::KhmerWords),
                    Some(Language::Burmese) => need(Pack::BurmeseWords),
                    None => {}
                }
                let pack = match scripts.get(c) {
                    script if CJK_SCRIPTS.contains(&script) => Some(Pack::Cjk),
                    Script::Arabic => Some(Pack::Arabic),
                    Script::Hebrew => Some(Pack::Hebrew),
                    _ if in_ranges(&emoji_cjk::EMOJI_AND_CJK, c) => {
                        Some(if *emoji { Pack::Emoji } else { Pack::Cjk })
                    }
                    _ if matches!(c, '\u{fe0f}' | '\u{20e3}') => (*emoji).then_some(Pack::Emoji),
                    _ if is_emoji_presentation(c)
                        || is_regional_indicator(c)
                        || only_emoji_covers(c) =>
                    {
                        Some(Pack::Emoji)
                    }
                    _ if offset == 0 && in_ranges(&cjk_only::CJK_ONLY, c) => Some(Pack::Cjk),
                    _ => None,
                };
                if let Some(pack) = pack {
                    need(pack);
                }
            }
        }
        Pack::LAZY
            .into_iter()
            .zip(found)
            .filter_map(|(p, f)| f.then_some(p))
            .collect()
    }
}

#[allow(deprecated)]
const ARABIC: u16 = icu_properties::props::Script::Arabic.to_icu4c_value();

const CJK_SCRIPTS: [icu_properties::props::Script; 5] = [
    icu_properties::props::Script::Han,
    icu_properties::props::Script::Hiragana,
    icu_properties::props::Script::Katakana,
    icu_properties::props::Script::Hangul,
    icu_properties::props::Script::Bopomofo,
];

fn is_cjk_mark(c: char) -> bool {
    matches!(
        c,
        '\u{300}'
            | '\u{301}'
            | '\u{304}'
            | '\u{307}'
            | '\u{30c}'
            | '\u{340}'
            | '\u{341}'
            | '\u{20dd}'
            | '\u{20de}'
            | '\u{302a}'..='\u{302f}' | '\u{3099}' | '\u{309a}'
    )
}

fn is_marked_cjk_symbol(cluster: &str) -> bool {
    let mut chars = cluster.chars().filter(|&c| !is_default_ignorable(c));
    let Some(base) = chars.next().filter(|c| !c.is_ascii()) else {
        return false;
    };
    let mut marks = chars.peekable();
    marks.peek().is_some() && marks.all(is_cjk_mark) && in_cjk_core(base)
}

fn in_cjk_core(c: char) -> bool {
    use skrifa::MetadataProvider;
    let core = SPECS.iter().find(|s| s.family == Family::NotoSansCjkCore);
    core.and_then(|spec| FontRef::new(spec.embedded?).ok())
        .is_some_and(|font| font.charmap().map(c).is_some())
}

fn script_pack(c: char, face: Option<&ScriptFace>) -> Option<Pack> {
    let covering = script_cover::SCRIPT_COVER
        .iter()
        .filter(|(_, ranges)| in_ranges(ranges, c))
        .map(|&(pack, _)| pack);
    let mut first = None;
    for pack in covering {
        if face.is_some_and(|f| f.pack == pack) {
            return Some(pack);
        }
        first.get_or_insert(pack);
    }
    first
}

#[derive(Clone, Copy)]
pub(crate) struct Around {
    pub(crate) script: Option<Family>,
    pub(crate) previous: FaceId,
}

pub(crate) struct ScriptFace {
    script: icu_properties::props::Script,
    pack: Pack,
    family: Family,
}

impl ScriptFace {
    #[allow(deprecated)]
    pub(crate) fn of(resolved: u16) -> Option<&'static ScriptFace> {
        let script = icu_properties::props::Script::from_icu4c_value(resolved);
        SCRIPT_FACES.iter().find(|f| f.script == script)
    }

    #[allow(deprecated)]
    pub(crate) fn family(resolved: u16) -> Option<Family> {
        let script = icu_properties::props::Script::from_icu4c_value(resolved);
        let cjk = || CJK_SCRIPTS.contains(&script).then_some(Family::NotoSansCjk);
        ScriptFace::of(resolved).map(|f| f.family).or_else(cjk)
    }
}

static SCRIPT_FACES: [ScriptFace; 8] = [
    ScriptFace {
        script: icu_properties::props::Script::Armenian,
        pack: Pack::Armenian,
        family: Family::NotoSansArmenian,
    },
    ScriptFace {
        script: icu_properties::props::Script::Bengali,
        pack: Pack::Bengali,
        family: Family::NotoSansBengali,
    },
    ScriptFace {
        script: icu_properties::props::Script::Devanagari,
        pack: Pack::Devanagari,
        family: Family::NotoSansDevanagari,
    },
    ScriptFace {
        script: icu_properties::props::Script::Georgian,
        pack: Pack::Georgian,
        family: Family::NotoSansGeorgian,
    },
    ScriptFace {
        script: icu_properties::props::Script::Khmer,
        pack: Pack::Khmer,
        family: Family::NotoSansKhmer,
    },
    ScriptFace {
        script: icu_properties::props::Script::Lao,
        pack: Pack::Lao,
        family: Family::NotoSansLao,
    },
    ScriptFace {
        script: icu_properties::props::Script::Tamil,
        pack: Pack::Tamil,
        family: Family::NotoSansTamil,
    },
    ScriptFace {
        script: icu_properties::props::Script::Thai,
        pack: Pack::Thai,
        family: Family::NotoSansThai,
    },
];

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Family {
    NotoSans,
    LiberationMono,
    NotoColorEmoji,
    NotoSansCjk,
    NotoSansArabic,
    NotoSansHebrew,
    NotoSansArmenian,
    NotoSansBengali,
    NotoSansDevanagari,
    NotoSansGeorgian,
    NotoSansKhmer,
    NotoSansLao,
    NotoSansTamil,
    NotoSansThai,
    NotoSansSymbols2,
    NotoSansCjkCore,
    NotoSansMath,
}

pub(crate) struct Spec {
    pub(crate) file: &'static str,
    pub(crate) sha256: &'static str,
    pub(crate) pack: Pack,
    pub(crate) family: Family,
    pub(crate) weight: u16,
    pub(crate) italic: bool,
    embedded: Option<&'static [u8]>,
}

macro_rules! core_face {
    ($file:literal, $sha:literal, $family:expr, $weight:literal, $italic:literal) => {
        Spec {
            file: $file,
            sha256: $sha,
            pack: Pack::Core,
            family: $family,
            weight: $weight,
            italic: $italic,
            embedded: Some(include_bytes!(concat!("../../../assets/fonts/", $file))),
        }
    };
}

macro_rules! lazy_face {
    ($file:literal, $sha:literal, $pack:expr, $family:expr) => {
        lazy_face!($file, $sha, $pack, $family, 400, false)
    };
    ($file:literal, $sha:literal, $pack:expr, $family:expr, $weight:literal, $italic:literal) => {
        Spec {
            file: $file,
            sha256: $sha,
            pack: $pack,
            family: $family,
            weight: $weight,
            italic: $italic,
            embedded: None,
        }
    };
}

pub(crate) static SPECS: [Spec; 23] = [
    core_face!(
        "NotoSans-Regular.ttf",
        "89c3c497f618fdaa0b2d1e98fef93582f28c71debd2c4a8cdf41f190ced2909d",
        Family::NotoSans,
        400,
        false
    ),
    core_face!(
        "NotoSans-Bold.ttf",
        "e83493c945848ecd4a9ad0f6d19164541a0d3e23a9c952304a00a46e00272ac5",
        Family::NotoSans,
        700,
        false
    ),
    lazy_face!(
        "NotoSans-Italic.ttf",
        "5d7618dda819443fd07301c84adcee9fe8960c873ea5e5e1f0f59db384b78082",
        Pack::SansItalic,
        Family::NotoSans,
        400,
        true
    ),
    lazy_face!(
        "NotoSans-BoldItalic.ttf",
        "4315b26e5afb62f70f5ffe0edaa3363e57765ff2af2beda12b6fef197e3e5f5a",
        Pack::SansBoldItalic,
        Family::NotoSans,
        700,
        true
    ),
    core_face!(
        "LiberationMono-Regular.ttf",
        "395fa5ab8d40c8eba390ced528744ea75a7f69aabf3e68b6f925ca0e39a27370",
        Family::LiberationMono,
        400,
        false
    ),
    core_face!(
        "LiberationMono-Bold.ttf",
        "626655e94dd82f3f42549daf995c921b0915fa8ab1f4b839559e8892ea41d240",
        Family::LiberationMono,
        700,
        false
    ),
    lazy_face!(
        "NotoColorEmoji.ttf",
        "93cdc4ee9aa40e2afceecc63da0ca05ec7aab4bec991ece51a6b52389f48a477",
        Pack::Emoji,
        Family::NotoColorEmoji
    ),
    lazy_face!(
        "NotoSansCJK-Regular.ttc",
        "b76b0433203017ca80401b2ee0dd69350349871c4b19d504c34dbdd80541690a",
        Pack::Cjk,
        Family::NotoSansCjk
    ),
    lazy_face!(
        "NotoSansArabic-Regular.ttf",
        "504d7407d86875acf7d04dfaa0fd7524d0b8797723bc4aa18022f29db25b0b6e",
        Pack::Arabic,
        Family::NotoSansArabic
    ),
    lazy_face!(
        "NotoSansHebrew-Regular.ttf",
        "436900d5ad77d33e4234247f3076eaecd25b92b9bea0519514f684140e3566a7",
        Pack::Hebrew,
        Family::NotoSansHebrew
    ),
    lazy_face!(
        "LiberationMono-Italic.ttf",
        "a71b2c25c89da05cf0e7c4dbba8d473fdead0b181ae56165217747d2c1f39215",
        Pack::MonoItalic,
        Family::LiberationMono,
        400,
        true
    ),
    lazy_face!(
        "LiberationMono-BoldItalic.ttf",
        "15eb161953e3ecc7fc05a3fec8a59e0f4e0a54a4e375736adf8e98d65981f813",
        Pack::MonoBoldItalic,
        Family::LiberationMono,
        700,
        true
    ),
    lazy_face!(
        "NotoSansArmenian-Regular.ttf",
        "9636c32c121f4fc1fc6963dfad60ea32c41889507118a46f83a818eacf40348e",
        Pack::Armenian,
        Family::NotoSansArmenian
    ),
    lazy_face!(
        "NotoSansBengali-Regular.ttf",
        "9bb35b3547829ecc42041b6017e87fd4c5f1da1edcd00f59171777050f346018",
        Pack::Bengali,
        Family::NotoSansBengali
    ),
    lazy_face!(
        "NotoSansDevanagari-Regular.ttf",
        "79a470365ccb210fa3c7d8d8ff2e005ef9d983cfd067f735a0caf7e15070ca9f",
        Pack::Devanagari,
        Family::NotoSansDevanagari
    ),
    lazy_face!(
        "NotoSansGeorgian-Regular.ttf",
        "ba75f2154fef9beac8439f94c631dc37ef9c708d32f9254bb019afdfa9aa3138",
        Pack::Georgian,
        Family::NotoSansGeorgian
    ),
    lazy_face!(
        "NotoSansKhmer-Regular.ttf",
        "bc9a5e2afcee249849e409aabe6e22330c479b878ea3e59bf5e7c84482d7ee53",
        Pack::Khmer,
        Family::NotoSansKhmer
    ),
    lazy_face!(
        "NotoSansLao-Regular.ttf",
        "6c3de7db369e85cba20255d161eeeb3d934ea3c4c51e2574c2ddcce79a25025c",
        Pack::Lao,
        Family::NotoSansLao
    ),
    lazy_face!(
        "NotoSansTamil-Regular.ttf",
        "a7bb7f92f165479af2f0556c4fd669b74c5959f464f603e18389b532f4d07a71",
        Pack::Tamil,
        Family::NotoSansTamil
    ),
    lazy_face!(
        "NotoSansThai-Regular.ttf",
        "dfbd5ed0f1e68c3cbc51aa08f646d1ab0e68e7c4ceab70a69e465225ff701f93",
        Pack::Thai,
        Family::NotoSansThai
    ),
    core_face!(
        "NotoSansSymbols2-Subset.ttf",
        "1df404321f0a16351786d96496ff8a46f83af8e8b6d0c4b1ea0b05998387415b",
        Family::NotoSansSymbols2,
        400,
        false
    ),
    core_face!(
        "NotoSansCJKjp-Subset.otf",
        "d8f88d1d80fa0609523e16b469aa16820a71199f40cf95e3d03b6bd754d12fc9",
        Family::NotoSansCjkCore,
        400,
        false
    ),
    core_face!(
        "NotoSansMath-Subset.ttf",
        "8f60816e33d766a1fa0bb42e81f601c0636fc821ec917fce7484a4d12025e3a4",
        Family::NotoSansMath,
        400,
        false
    ),
];

const CJK_JP: [Family; 2] = [Family::NotoSansCjkCore, Family::NotoSansCjk];

const SYSTEM_FALLBACK: [Family; 17] = [
    Family::NotoSans,
    Family::NotoSansCjkCore,
    Family::NotoSansCjk,
    Family::NotoSansArabic,
    Family::NotoSansHebrew,
    Family::NotoSansArmenian,
    Family::NotoSansBengali,
    Family::NotoSansDevanagari,
    Family::NotoSansGeorgian,
    Family::NotoSansKhmer,
    Family::NotoSansLao,
    Family::NotoSansTamil,
    Family::NotoSansThai,
    Family::NotoColorEmoji,
    Family::LiberationMono,
    Family::NotoSansSymbols2,
    Family::NotoSansMath,
];

#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct FamilyList {
    expanded: Vec<Family>,
    named: Vec<Family>,
}

impl FamilyList {
    pub fn parse(css: &str) -> FamilyList {
        let mut out = FamilyList::default();
        for name in css.split(',') {
            let name = name.trim().trim_matches(|c| c == '"' || c == '\'').trim();
            let found: &[Family] = match name.to_ascii_lowercase().as_str() {
                "noto sans" => &[Family::NotoSans],
                "liberation mono" | "courier new" | "courier" => &[Family::LiberationMono],
                "noto color emoji" | "emoji" => &[Family::NotoColorEmoji],
                "noto sans cjk jp" => &CJK_JP,
                "noto sans arabic" => &[Family::NotoSansArabic],
                "noto sans hebrew" => &[Family::NotoSansHebrew],
                "noto sans armenian" => &[Family::NotoSansArmenian],
                "noto sans bengali" => &[Family::NotoSansBengali],
                "noto sans devanagari" => &[Family::NotoSansDevanagari],
                "noto sans georgian" => &[Family::NotoSansGeorgian],
                "noto sans khmer" => &[Family::NotoSansKhmer],
                "noto sans lao" => &[Family::NotoSansLao],
                "noto sans tamil" => &[Family::NotoSansTamil],
                "noto sans thai" => &[Family::NotoSansThai],
                "sans-serif" => &[
                    Family::NotoSans,
                    Family::NotoSansCjkCore,
                    Family::NotoSansCjk,
                    Family::NotoColorEmoji,
                ],
                "serif" => &[Family::NotoSans],
                "monospace" => &[Family::LiberationMono],
                _ => &[],
            };
            let generic = name.eq_ignore_ascii_case("sans-serif");
            let named = if generic { &found[..1] } else { found };
            for (list, families) in [(&mut out.expanded, found), (&mut out.named, named)] {
                for f in families {
                    if !list.contains(f) {
                        list.push(*f);
                    }
                }
            }
        }
        out
    }

    pub fn families(&self) -> &[Family] {
        &self.expanded
    }
}

#[derive(Clone)]
enum Bytes {
    Static(&'static [u8]),
    Owned(Arc<Vec<u8>>),
}

impl AsRef<[u8]> for Bytes {
    fn as_ref(&self) -> &[u8] {
        match self {
            Bytes::Static(b) => b,
            Bytes::Owned(v) => v,
        }
    }
}

pub(crate) fn fake_bold(size: f32) -> f32 {
    let t = ((size - 9.0) / 27.0).clamp(0.0, 1.0);
    size * (1.0 / 24.0 + t * (1.0 / 32.0 - 1.0 / 24.0))
}

pub struct Face {
    pub id: FaceId,
    pub(crate) font: Font,
    bytes: Bytes,
    pub upem: f32,
    pub ascent: f32,
    pub descent: f32,
    pub x_height: f32,
    pub(crate) strike_ppem: Option<f32>,
    pub(crate) layout_rules: u32,
}

impl Face {
    fn load(id: FaceId, bytes: Bytes) -> Result<Face, FontError> {
        let spec = &SPECS[id as usize];
        Face::read(id, bytes).ok_or(FontError::Invalid(spec.file))
    }

    pub(crate) fn embedded(id: FaceId, bytes: Vec<u8>) -> Option<Face> {
        let mut face = Face::read(id, Bytes::Owned(Arc::new(bytes)))?;
        let font = face.font_ref();
        let known = |tag: &[u8; 4]| font.table_data(Tag::new(tag)).is_some();
        let unread = [b"morx", b"mort", b"kerx", b"fvar"].into_iter().any(known);
        let sized = (16.0..=16_384.0).contains(&face.upem);
        if unread || !sized || face.is_emoji() {
            return None;
        }
        let count = |features: Option<u16>, lookups: Option<u16>| {
            u32::from(features.unwrap_or(0)) + u32::from(lookups.unwrap_or(0))
        };
        let gsub = font.gsub().ok().map_or(0, |table| {
            let features = table.feature_list().ok().map(|list| list.feature_count());
            count(
                features,
                table.lookup_list().ok().map(|list| list.lookup_count()),
            )
        });
        let gpos = font.gpos().ok().map_or(0, |table| {
            let features = table.feature_list().ok().map(|list| list.feature_count());
            count(
                features,
                table.lookup_list().ok().map(|list| list.lookup_count()),
            )
        });
        let kern = font.table_data(Tag::new(b"kern"));
        let pairs = kern.and_then(|table| table.read_at::<u16>(2).ok());
        face.layout_rules = gsub + gpos + u32::from(pairs.unwrap_or(0));
        Some(face)
    }

    fn read(id: FaceId, bytes: Bytes) -> Option<Face> {
        let font = match &bytes {
            Bytes::Static(b) => Font::new(*b, 0),
            Bytes::Owned(v) => Font::new(Arc::clone(v) as Arc<dyn AsRef<[u8]> + Send + Sync>, 0),
        }?;
        let sk = FontRef::from_index(bytes.as_ref(), 0).ok()?;
        let (head, hhea) = (sk.head().ok()?, sk.hhea().ok()?);
        let x_height = sk.os2().ok().and_then(|os2| os2.sx_height()).unwrap_or(0);
        let strike_ppem = BitmapStrikes::new(&sk).iter().next().map(|s| s.ppem());
        Some(Face {
            id,
            font,
            upem: head.units_per_em() as f32,
            ascent: hhea.ascender().to_i16() as f32,
            descent: -(hhea.descender().to_i16() as f32),
            x_height: x_height as f32,
            strike_ppem,
            layout_rules: 0,
            bytes,
        })
    }

    pub(crate) fn font_ref(&self) -> FontRef<'_> {
        match FontRef::from_index(self.bytes.as_ref(), 0) {
            Ok(f) => f,
            Err(_) => unreachable!("face bytes were parsed at load"),
        }
    }

    pub(crate) fn is_embedded(&self) -> bool {
        self.id >= EMBEDDED
    }

    pub(crate) fn is(&self, family: Family) -> bool {
        !self.is_embedded() && self.family() == family
    }

    pub fn family(&self) -> Family {
        SPECS[self.id as usize].family
    }

    pub fn file(&self) -> &'static str {
        SPECS[self.id as usize].file
    }

    pub fn weight(&self) -> u16 {
        SPECS[self.id as usize].weight
    }

    pub fn pack(&self) -> Pack {
        SPECS[self.id as usize].pack
    }

    pub fn is_emoji(&self) -> bool {
        self.strike_ppem.is_some()
    }

    pub(crate) fn has_bitmap(&self, glyph: u32) -> bool {
        BitmapStrikes::new(&self.font_ref())
            .iter()
            .any(|strike| strike.get(skrifa::GlyphId::new(glyph)).is_some())
    }

    pub(crate) fn covers(&self, c: char) -> bool {
        ShaperFont::new(&self.font)
            .nominal_glyph(c as u32)
            .is_some()
    }

    pub(crate) fn covers_text(&self, c: char) -> bool {
        use harfrust::unicode::{decompose, Decomposed};
        if self.covers(c) {
            return true;
        }
        let font = ShaperFont::new(&self.font);
        let has = |cp| font.nominal_glyph(cp).is_some();
        let mark = |cp| char::from_u32(cp).is_some_and(|c| COMBINING_DIACRITICS.contains(&c));
        match decompose(c as u32) {
            Some(Decomposed::Singleton(a)) => mark(c as u32) && has(a),
            Some(Decomposed::Pair(a, b)) => mark(b) && has(a) && has(b),
            None => false,
        }
    }

    pub fn rounded_metrics(&self, size: f32, subpixel: bool) -> (f32, f32) {
        let size = effective_size(size);
        let descent = self.descent * size / self.upem;
        let (a, d) = ((self.ascent * size / self.upem).round(), descent.round());
        if subpixel && d < descent && a >= 1.0 {
            (a - 1.0, d + 1.0)
        } else {
            (a, d)
        }
    }
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum FontError {
    Unknown { sha256: String },
    Invalid(&'static str),
}

impl fmt::Display for FontError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            FontError::Unknown { sha256 } => {
                write!(
                    f,
                    "pack file with SHA-256 {sha256} is in neither assets/fonts.lock.json nor assets/dictionaries.lock.json"
                )
            }
            FontError::Invalid(file) => write!(f, "pack file {file} does not parse"),
        }
    }
}

impl std::error::Error for FontError {}

pub(crate) struct WordList {
    file: &'static str,
    sha256: &'static str,
    pack: Pack,
    language: Language,
}

pub(crate) static WORD_LISTS: [WordList; 4] = [
    WordList {
        file: "thaidict.dict",
        sha256: "ea47ae521cea65077bf047a75d1e9d28c495ec2f8cf4d2734fcb65a888229be9",
        pack: Pack::ThaiWords,
        language: Language::Thai,
    },
    WordList {
        file: "laodict.dict",
        sha256: "528583dd3b7fb12ad703ce193d39a81d0147f776e8d2823d2eb8eaf30251b85e",
        pack: Pack::LaoWords,
        language: Language::Lao,
    },
    WordList {
        file: "khmerdict.dict",
        sha256: "583ef4cbb9bb4fe67f9e66e3a55257b3502ac894ab809bd36b8ea93196b67eb6",
        pack: Pack::KhmerWords,
        language: Language::Khmer,
    },
    WordList {
        file: "burmesedict.dict",
        sha256: "99f1b2afe6672bc495a872e85dd5ed2be5ffc4d9b8377deff2dbc18a2b4538e5",
        pack: Pack::BurmeseWords,
        language: Language::Burmese,
    },
];

pub struct Fonts {
    faces: Vec<Option<Face>>,
    dictionaries: [Option<Dictionary>; 4],
    wanted: AtomicU32,
    preflight: bool,
    state: Arc<()>,
}

impl Default for Fonts {
    fn default() -> Self {
        Fonts::new()
    }
}

impl Fonts {
    pub fn new() -> Fonts {
        let faces = SPECS
            .iter()
            .enumerate()
            .map(|(i, spec)| {
                spec.embedded
                    .map(|b| match Face::load(i as FaceId, Bytes::Static(b)) {
                        Ok(face) => face,
                        Err(e) => unreachable!("embedded core face does not load: {e}"),
                    })
            })
            .collect();
        Fonts {
            faces,
            dictionaries: [None, None, None, None],
            wanted: AtomicU32::new(0),
            preflight: false,
            state: Arc::default(),
        }
    }

    pub fn preflight() -> Fonts {
        Fonts {
            preflight: true,
            ..Fonts::new()
        }
    }

    pub(crate) fn state(&self) -> &Arc<()> {
        &self.state
    }

    pub(crate) fn is_preflight(&self) -> bool {
        self.preflight
    }

    pub(crate) fn want(&self, text: &str, resolved: &[u16]) {
        for pack in Pack::needed_by_resolved(text, resolved) {
            self.mark(pack);
        }
    }

    fn mark(&self, pack: Pack) {
        if let Some(i) = Pack::LAZY.iter().position(|&p| p == pack) {
            self.wanted.fetch_or(1 << i, Ordering::Relaxed);
        }
    }

    fn want_face(&self, drawn: FaceId, weight: u16, italic: bool) {
        let family = SPECS[drawn as usize].family;
        if let Some(id) = closest(family, weight, italic, |_| true) {
            self.mark(SPECS[id as usize].pack);
        }
    }

    pub fn wanted(&self) -> Vec<Pack> {
        let bits = self.wanted.load(Ordering::Relaxed);
        Pack::LAZY
            .into_iter()
            .enumerate()
            .filter(|(i, _)| bits & (1 << i) != 0)
            .map(|(_, p)| p)
            .collect()
    }

    pub fn register(&mut self, data: Vec<u8>) -> Result<Pack, FontError> {
        let digest = hex(&Sha256::digest(&data));
        if let Some(id) = SPECS.iter().position(|s| s.sha256 == digest) {
            self.put(id, Bytes::Owned(Arc::new(data)))?;
            return Ok(SPECS[id].pack);
        }
        self.register_words(&digest, Cow::Owned(data))
    }

    pub fn register_static(&mut self, data: &'static [u8]) -> Result<Pack, FontError> {
        let digest = hex(&Sha256::digest(data));
        if let Some(id) = SPECS.iter().position(|s| s.sha256 == digest) {
            self.put(id, Bytes::Static(data))?;
            return Ok(SPECS[id].pack);
        }
        self.register_words(&digest, Cow::Borrowed(data))
    }

    pub fn register_trusted(&mut self, pack: Pack, data: &'static [u8]) -> Result<(), FontError> {
        if let Some(id) = WORD_LISTS.iter().position(|w| w.pack == pack) {
            return self.load_words(id, Cow::Borrowed(data));
        }
        let lazy = |s: &Spec| s.pack == pack && s.embedded.is_none();
        if let Some(id) = SPECS.iter().position(lazy) {
            self.put(id, Bytes::Static(data))?;
        }
        Ok(())
    }

    fn put(&mut self, id: usize, data: Bytes) -> Result<(), FontError> {
        self.faces[id] = Some(Face::load(id as FaceId, data)?);
        self.state = Arc::default();
        Ok(())
    }

    fn register_words(
        &mut self,
        digest: &str,
        data: Cow<'static, [u8]>,
    ) -> Result<Pack, FontError> {
        let Some(id) = WORD_LISTS.iter().position(|w| w.sha256 == digest) else {
            return Err(FontError::Unknown {
                sha256: digest.to_string(),
            });
        };
        self.load_words(id, data)?;
        Ok(WORD_LISTS[id].pack)
    }

    fn load_words(&mut self, id: usize, data: Cow<'static, [u8]>) -> Result<(), FontError> {
        let invalid = FontError::Invalid(WORD_LISTS[id].file);
        self.dictionaries[id] = Some(Dictionary::parse(data).ok_or(invalid)?);
        self.state = Arc::default();
        Ok(())
    }

    pub fn loaded(&self, pack: Pack) -> bool {
        if let Some(id) = WORD_LISTS.iter().position(|w| w.pack == pack) {
            return self.dictionaries[id].is_some();
        }
        SPECS
            .iter()
            .zip(&self.faces)
            .filter(|(s, _)| s.pack == pack)
            .all(|(_, f)| f.is_some())
    }

    pub(crate) fn dictionary(&self, language: Language) -> Option<&Dictionary> {
        WORD_LISTS
            .iter()
            .zip(&self.dictionaries)
            .find(|(w, _)| w.language == language)
            .and_then(|(_, d)| d.as_ref())
    }

    pub fn face(&self, id: FaceId) -> Option<&Face> {
        let id = id & !(SYNTHETIC_BOLD | SYNTHETIC_SLANT);
        self.faces.get(id as usize).and_then(Option::as_ref)
    }

    pub(crate) fn expect(&self, id: FaceId) -> &Face {
        match self.face(id) {
            Some(f) => f,
            None => unreachable!("face {id} was selected while unloaded"),
        }
    }

    fn matching(&self, family: Family, weight: u16, italic: bool) -> Option<FaceId> {
        closest(family, weight, italic, |id| self.faces[id].is_some())
    }

    pub(crate) fn primary(&self, families: &FamilyList, weight: u16, italic: bool) -> FaceId {
        let named = families.families().iter();
        named
            .chain([&Family::NotoSans])
            .find_map(|f| self.matching(*f, weight, italic))
            .inspect(|&id| self.want_face(id, weight, italic))
            .unwrap_or(0)
    }

    pub(crate) fn select(
        &self,
        primary: FaceId,
        families: &FamilyList,
        weight: u16,
        italic: bool,
        cluster: &str,
        around: Around,
    ) -> FaceId {
        let Around { script, previous } = around;
        if emoji_prefix(cluster).is_some() {
            if let Some(e) = self.matching(Family::NotoColorEmoji, 400, false) {
                return e;
            }
        }
        let mut required: Vec<char> = cluster
            .chars()
            .filter(|&c| !is_default_ignorable(c))
            .collect();
        let ignorable = required.is_empty();
        if ignorable {
            required.extend(cluster.chars());
        }
        let covers = |id: FaceId| {
            let face = self.expect(id);
            required.iter().all(|&c| face.covers_text(c))
        };
        if covers(primary) {
            return primary;
        }
        if ignorable {
            return if covers(previous) { previous } else { primary };
        }
        let drawn = |id: FaceId| styled(id, weight, italic);
        let covering = |&family: &Family| {
            self.matching(family, weight, italic)
                .filter(|&id| covers(id))
                .inspect(|&id| self.want_face(id, weight, italic))
                .map(drawn)
        };
        let named = families.named.iter().find_map(covering);
        if let Some(id) = named {
            return id;
        }
        let regular = |&family: &Family| self.matching(family, 400, false);
        let covering = |family: Family| regular(&family).filter(|&id| covers(id));
        let (own, last) = match script {
            Some(Family::NotoSansCjk) => (None, script),
            _ => (script, None),
        };
        let first = || {
            let base = fallback_base(cluster);
            let id = SYSTEM_FALLBACK
                .iter()
                .filter_map(regular)
                .find(|&id| self.expect(id).covers_text(base))?;
            let whole = SPECS[id as usize].family == Family::NotoSansCjkCore && !covers(id);
            let id = if whole {
                regular(&Family::NotoSansCjk)?
            } else {
                id
            };
            covers(id).then_some(id)
        };
        (own.and_then(covering).or_else(first))
            .or_else(|| last.and_then(covering))
            .map_or(primary, drawn)
    }
}

pub(crate) fn styled(id: FaceId, weight: u16, italic: bool) -> FaceId {
    let spec = &SPECS[id as usize];
    let bold = spec.family != Family::NotoColorEmoji && weight >= 600 && spec.weight < 600;
    let slant = italic && !spec.italic;
    id | if bold { SYNTHETIC_BOLD } else { 0 } | if slant { SYNTHETIC_SLANT } else { 0 }
}

fn fallback_base(cluster: &str) -> char {
    use icu_properties::props::Script;
    let scripts = icu_properties::CodePointMapData::<Script>::new();
    let definite = |&c: &char| !matches!(scripts.get(c), Script::Common | Script::Inherited);
    let first = cluster.chars().next().unwrap_or('\0');
    cluster.chars().skip(1).find(definite).unwrap_or(first)
}

fn closest(
    family: Family,
    weight: u16,
    italic: bool,
    usable: impl Fn(usize) -> bool,
) -> Option<FaceId> {
    let candidates: Vec<(FaceId, &Spec)> = SPECS
        .iter()
        .enumerate()
        .filter(|(i, s)| s.family == family && usable(*i))
        .map(|(i, s)| (i as FaceId, s))
        .collect();
    let style: Vec<&(FaceId, &Spec)> = {
        let same: Vec<_> = candidates
            .iter()
            .filter(|(_, s)| s.italic == italic)
            .collect();
        if same.is_empty() {
            candidates.iter().collect()
        } else {
            same
        }
    };
    let weights: Vec<u16> = style.iter().map(|(_, s)| s.weight).collect();
    let w = css_weight(weight, &weights)?;
    style.iter().find(|(_, s)| s.weight == w).map(|(id, _)| *id)
}

fn css_weight(desired: u16, available: &[u16]) -> Option<u16> {
    if available.contains(&desired) {
        return Some(desired);
    }
    let mut sorted = available.to_vec();
    sorted.sort_unstable();
    let above = |lo: u16| sorted.iter().copied().find(|&w| w > lo);
    let below = |hi: u16| sorted.iter().rev().copied().find(|&w| w < hi);
    match desired {
        400..=500 => sorted
            .iter()
            .copied()
            .find(|&w| w > desired && w <= 500)
            .or_else(|| below(desired))
            .or_else(|| above(500)),
        d if d < 400 => below(d).or_else(|| above(d)),
        d => above(d).or_else(|| below(d)),
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn only_emoji_covers(c: char) -> bool {
    in_ranges(&emoji_only::EMOJI_ONLY, c)
}

pub(crate) fn in_ranges(ranges: &[std::ops::RangeInclusive<char>], c: char) -> bool {
    ranges
        .binary_search_by(|r| {
            if *r.end() < c {
                std::cmp::Ordering::Less
            } else if *r.start() > c {
                std::cmp::Ordering::Greater
            } else {
                std::cmp::Ordering::Equal
            }
        })
        .is_ok()
}

fn is_emoji_presentation(c: char) -> bool {
    use icu_properties::props::EmojiPresentation;
    use icu_properties::CodePointSetData;
    CodePointSetData::new::<EmojiPresentation>().contains(c)
}

fn is_emoji_modifier_base(c: char) -> bool {
    use icu_properties::props::EmojiModifierBase;
    use icu_properties::CodePointSetData;
    CodePointSetData::new::<EmojiModifierBase>().contains(c)
}

pub(crate) fn effective_size(size: f32) -> f32 {
    (size * 100.0).floor() / 100.0
}

pub(crate) fn is_default_ignorable(c: char) -> bool {
    matches!(
        c,
        '\u{ad}'
            | '\u{34f}'
            | '\u{61c}'
            | '\u{17b4}'..='\u{17b5}'
            | '\u{180b}'..='\u{180f}'
            | '\u{200b}'..='\u{200f}'
            | '\u{202a}'..='\u{202e}'
            | '\u{2060}'..='\u{206f}'
            | '\u{fe00}'..='\u{fe0f}'
            | '\u{feff}'
            | '\u{fff0}'..='\u{fff8}'
            | '\u{1d173}'..='\u{1d17a}'
            | '\u{e0000}'..='\u{e0fff}'
    )
}

pub(crate) fn script_cuts<'a>(
    cluster: &'a str,
    scripts: &'a [u16],
) -> impl Iterator<Item = usize> + 'a {
    use icu_properties::props::Script;
    let of = icu_properties::CodePointMapData::<Script>::new();
    let own = move |c: char| !matches!(of.get(c), Script::Common | Script::Inherited);
    let later = cluster.char_indices().skip(1);
    later
        .filter(move |&(at, c)| scripts[at] != scripts[at - 1] && own(c))
        .map(|(at, _)| at)
}

pub(crate) fn emoji_cuts(cluster: &str) -> Vec<usize> {
    use icu_properties::props::{EmojiModifier, ExtendedPictographic, GraphemeClusterBreak};
    use icu_properties::{CodePointMapData, CodePointSetData};
    let mut cuts = Vec::new();
    let text = text_emoji(cluster);
    if cluster.chars().nth(1).is_none() || text.is_none() && emoji_prefix(cluster).is_none() {
        return cuts;
    }
    let pictures = CodePointSetData::new::<ExtendedPictographic>();
    let modifiers = CodePointSetData::new::<EmojiModifier>();
    let breaks = CodePointMapData::<GraphemeClusterBreak>::new();
    let picture = |c: char| pictures.contains(c) && !modifiers.contains(c);
    let joins = |c: char| {
        picture(c)
            || modifiers.contains(c)
            || matches!(c, '\u{200d}' | '\u{fe0e}' | '\u{fe0f}')
            || is_regional_indicator(c)
            || ('\u{e0020}'..='\u{e007f}').contains(&c)
    };
    let mut chars = cluster.char_indices().peekable();
    while chars
        .next_if(|&(_, c)| breaks.get(c) == GraphemeClusterBreak::Prepend)
        .is_some()
    {}
    let mut previous = chars.next().map_or('\0', |(_, c)| c);
    let keycap = matches!(previous, '0'..='9' | '#' | '*');
    let mut emoji = text.is_none();
    if chars.next_if(|_| text == Some('\u{fe0e}')).is_some() {
        cuts.extend(chars.peek().map(|&(at, _)| at));
    }
    while let Some((at, c)) = chars.next() {
        let mut selected = || chars.peek().is_some_and(|&(_, next)| next == '\u{fe0f}');
        if emoji && !joins(c) && !(keycap && previous == '\u{fe0f}' && c == '\u{20e3}') {
            cuts.push(at);
            emoji = false;
        } else if !emoji && picture(c) && (is_emoji_presentation(c) || selected()) {
            cuts.push(at);
            emoji = true;
        }
        previous = c;
    }
    cuts
}

fn text_emoji(cluster: &str) -> Option<char> {
    let mut chars = cluster.chars();
    let (base, next) = (chars.next()?, chars.next()?);
    let emoji = icu_properties::CodePointSetData::new::<icu_properties::props::Emoji>();
    let keycap = matches!(base, '0'..='9' | '#' | '*') && cluster.contains('\u{20e3}');
    let sequence = match next {
        '\u{20e0}' => true,
        '\u{fe0e}' => !keycap && !is_regional_indicator(base),
        _ => false,
    };
    (sequence && emoji.contains(base)).then_some(next)
}

fn is_regional_indicator(c: char) -> bool {
    ('\u{1f1e6}'..='\u{1f1ff}').contains(&c)
}

pub(crate) fn emoji_prefix(cluster: &str) -> Option<&str> {
    let first = cluster.chars().next()?;
    if text_emoji(cluster) == Some('\u{20e0}') {
        return None;
    }
    let keycap = cluster.contains('\u{20e3}');
    if keycap || cluster.contains('\u{fe0f}') {
        use icu_properties::props::{Emoji, EmojiModifier, GraphemeClusterBreak};
        use icu_properties::{CodePointMapData, CodePointSetData};
        let breaks = CodePointMapData::<GraphemeClusterBreak>::new();
        let mut chars = cluster.chars();
        let base = chars.find(|&c| breaks.get(c) != GraphemeClusterBreak::Prepend)?;
        if keycap && matches!(base, '0'..='9' | '#' | '*') {
            let modifiers = CodePointSetData::new::<EmojiModifier>();
            let tail = chars
                .as_str()
                .strip_prefix('\u{fe0f}')?
                .trim_start_matches(|c| modifiers.contains(c));
            return Some(if tail.starts_with('\u{20e3}') {
                cluster
            } else {
                &cluster[..cluster.len() - tail.len()]
            });
        }
        if first == '\u{20e3}' {
            return Some(cluster);
        }
        if cluster.contains('\u{fe0f}') {
            return CodePointSetData::new::<Emoji>()
                .contains(base)
                .then_some(cluster);
        }
    }
    if cluster.contains('\u{fe0e}') {
        return None;
    }
    if is_regional_indicator(first) {
        let next = cluster.chars().nth(1);
        return next.is_none_or(is_regional_indicator).then_some(cluster);
    }
    (is_emoji_presentation(first)
        || is_emoji_modifier_base(first)
        || (cluster.contains('\u{200d}') && cluster.chars().any(is_emoji_presentation)))
    .then_some(cluster)
}

#[cfg(test)]
mod tests {
    use super::*;
    use skrifa::MetadataProvider;
    use std::ops::RangeInclusive;
    use std::path::Path;

    fn pinned_fonts() -> Fonts {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/fonts");
        let mut fonts = Fonts::new();
        for spec in SPECS.iter().filter(|s| s.embedded.is_none()) {
            let file = dir.join(spec.file);
            let bytes = std::fs::read(&file).unwrap_or_else(|e| panic!("{}: {e}", file.display()));
            fonts.register(bytes).unwrap_or_else(|e| panic!("{e}"));
        }
        fonts
    }

    fn covered_only_by(
        fonts: &Fonts,
        families: &[Family],
        besides: Option<Family>,
    ) -> Vec<RangeInclusive<char>> {
        use icu_properties::props::Script;
        let scripts = icu_properties::CodePointMapData::<Script>::new();
        let ids: Vec<FaceId> = families
            .iter()
            .map(|&f| {
                fonts
                    .matching(f, 400, false)
                    .unwrap_or_else(|| panic!("{f:?} is not loaded"))
            })
            .collect();
        let others: Vec<&Face> = fonts
            .faces
            .iter()
            .flatten()
            .filter(|f| !ids.contains(&f.id) && Some(f.family()) != besides)
            .collect();
        let mut ranges: Vec<RangeInclusive<char>> = Vec::new();
        for c in fonts
            .expect(ids[0])
            .font_ref()
            .charmap()
            .mappings()
            .filter(|(_, glyph)| glyph.to_u32() != 0)
            .filter_map(|(c, _)| char::from_u32(c))
            .filter(|&c| ids.iter().all(|&id| fonts.expect(id).covers(c)))
            .filter(|&c| others.iter().all(|f| !f.covers(c)))
            .filter(|&c| !CJK_SCRIPTS.contains(&scripts.get(c)))
        {
            match ranges.last_mut() {
                Some(r) if *r.end() as u32 + 1 == c as u32 => *r = *r.start()..=c,
                _ => ranges.push(c..=c),
            }
        }
        ranges
    }

    fn matches_table(
        table: &[RangeInclusive<char>],
        ranges: &[RangeInclusive<char>],
        name: &str,
        file: &str,
    ) {
        if std::env::var_os("SOSIE_BLESS").is_some() {
            let rows: String = ranges
                .iter()
                .map(|r| {
                    format!(
                        "    '\\u{{{:x}}}'..='\\u{{{:x}}}',\n",
                        *r.start() as u32,
                        *r.end() as u32
                    )
                })
                .collect();
            let source = format!(
                "use std::ops::RangeInclusive;\n\npub(super) const {name}: [RangeInclusive<char>; {}] = [\n{rows}];\n",
                ranges.len()
            );
            std::fs::write(Path::new(env!("CARGO_MANIFEST_DIR")).join(file), source).unwrap();
            return;
        }
        assert_eq!(table, ranges, "rerun with SOSIE_BLESS=1 to rewrite {file}");
    }

    #[test]
    fn emoji_only_lists_the_code_points_that_only_noto_color_emoji_covers_in_body_text() {
        let ranges = covered_only_by(
            &pinned_fonts(),
            &[Family::NotoColorEmoji],
            Some(Family::LiberationMono),
        );
        matches_table(
            &emoji_only::EMOJI_ONLY,
            &ranges,
            "EMOJI_ONLY",
            "src/fonts/emoji_only.rs",
        );
    }

    #[test]
    fn cjk_only_lists_the_symbols_that_only_noto_sans_cjk_covers() {
        let ranges = covered_only_by(&pinned_fonts(), &[Family::NotoSansCjk], None);
        matches_table(
            &cjk_only::CJK_ONLY,
            &ranges,
            "CJK_ONLY",
            "src/fonts/cjk_only.rs",
        );
    }

    #[test]
    fn a_symbol_subset_holds_only_characters_that_no_other_face_covers() {
        let fonts = pinned_fonts();
        for family in [Family::NotoSansSymbols2, Family::NotoSansMath] {
            let face = fonts.expect(fonts.matching(family, 400, false).unwrap());
            let held = face.font_ref().charmap().mappings().count();
            let only = covered_only_by(&fonts, &[family], None);
            let only: usize = only.into_iter().map(Iterator::count).sum();
            assert_eq!(only, held, "{family:?}");
        }
    }

    #[test]
    fn emoji_and_cjk_lists_the_code_points_that_only_the_emoji_and_cjk_fonts_cover() {
        let ranges = covered_only_by(
            &pinned_fonts(),
            &[Family::NotoColorEmoji, Family::NotoSansCjk],
            None,
        );
        matches_table(
            &emoji_cjk::EMOJI_AND_CJK,
            &ranges,
            "EMOJI_AND_CJK",
            "src/fonts/emoji_cjk.rs",
        );
    }

    #[derive(serde::Deserialize)]
    struct Measured {
        sans: String,
        mono: String,
        rows: Vec<MeasuredRow>,
    }

    #[derive(serde::Deserialize)]
    struct MeasuredRow {
        text: String,
        stack: String,
        families: Vec<String>,
    }

    fn fonts_of(packs: &[Pack]) -> Fonts {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/fonts");
        let mut fonts = Fonts::new();
        for spec in SPECS.iter().filter(|s| packs.contains(&s.pack)) {
            fonts
                .register(std::fs::read(dir.join(spec.file)).unwrap())
                .unwrap_or_else(|e| panic!("{e}"));
        }
        fonts
    }

    #[test]
    fn a_shared_symbol_inside_an_emoji_sequence_needs_only_the_emoji_pack() {
        let all = pinned_fonts();
        let stack =
            FamilyList::parse(r#""Noto Sans", Helvetica, Arial, sans-serif, "Apple Color Emoji""#);
        let primary = all.primary(&stack, 400, false);
        for text in ["🚶\u{200d}➡", "🚶🏽\u{200d}➡", "🧑\u{200d}🦼\u{200d}➡"] {
            assert_eq!(Pack::needed_by(text), [Pack::Emoji], "{text}");
            let drawn = all.expect(all.select(
                primary,
                &stack,
                400,
                false,
                text,
                Around {
                    script: None,
                    previous: primary,
                },
            ));
            assert_eq!(drawn.family(), Family::NotoColorEmoji, "{text}");
        }
        assert_eq!(Pack::needed_by("➡"), [Pack::Cjk]);
    }

    #[test]
    fn emoji_and_cjk_code_points_draw_in_the_face_chromium_draws_with_the_packs_they_request() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/emoji-cjk-faces.json");
        let measured: Measured = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        let measured_points: Vec<char> = measured
            .rows
            .iter()
            .filter(|r| r.stack == "sans" && r.text.chars().count() == 1)
            .filter_map(|r| r.text.chars().next())
            .collect();
        let table_points: Vec<char> = emoji_cjk::EMOJI_AND_CJK
            .iter()
            .flat_map(|r| r.clone())
            .collect();
        assert_eq!(
            measured_points, table_points,
            "rerun tools/oracle/capture-emoji-cjk.sh"
        );
        let all = pinned_fonts();
        let emoji = fonts_of(&[Pack::Emoji]);
        let cjk = fonts_of(&[Pack::Cjk]);
        for row in &measured.rows {
            let stack = FamilyList::parse(if row.stack == "sans" {
                &measured.sans
            } else {
                &measured.mono
            });
            let want = match row.families.as_slice() {
                [f] if f == "Noto Color Emoji" => Family::NotoColorEmoji,
                [f] if f == "Noto Sans CJK JP" => Family::NotoSansCjk,
                other => panic!("{:?}: {other:?}", row.text),
            };
            let packs = Pack::needed_by(&row.text);
            let (pack, only) = if want == Family::NotoColorEmoji {
                (Pack::Emoji, &emoji)
            } else {
                (Pack::Cjk, &cjk)
            };
            assert_eq!(
                packs,
                [pack],
                "{:?} requests other packs than it draws with",
                row.text
            );
            for (fonts, label) in [(&all, "all fonts"), (only, "its pack")] {
                let primary = fonts.primary(&stack, 400, false);
                let drawn = fonts
                    .expect(fonts.select(
                        primary,
                        &stack,
                        400,
                        false,
                        &row.text,
                        Around {
                            script: None,
                            previous: primary,
                        },
                    ))
                    .family();
                assert_eq!(drawn, want, "{:?} in {} with {label}", row.text, row.stack);
            }
        }
    }

    fn family_name(family: Family) -> String {
        match family {
            Family::NotoSans => "Noto Sans".into(),
            Family::LiberationMono => "Liberation Mono".into(),
            Family::NotoColorEmoji => "Noto Color Emoji".into(),
            Family::NotoSansCjk => "Noto Sans CJK JP".into(),
            other => SCRIPT_FACES
                .iter()
                .map(|f| f.family)
                .chain([Family::NotoSansArabic, Family::NotoSansHebrew])
                .find(|&f| f == other)
                .map(|f| {
                    let spec = SPECS.iter().find(|s| s.family == f).unwrap();
                    let stem = spec.file.trim_end_matches("-Regular.ttf");
                    format!("Noto Sans {}", &stem["NotoSans".len()..])
                })
                .unwrap(),
        }
    }

    fn drawn_families(fonts: &Fonts, stack: &FamilyList, text: &str) -> Vec<String> {
        let resolved = crate::script::resolve(text);
        let primary = fonts.primary(stack, 400, false);
        let bounds = crate::linebreak::grapheme_boundaries(text);
        let mut previous = primary;
        let mut drawn: Vec<String> = bounds
            .windows(2)
            .map(|w| {
                let cluster = &text[w[0]..w[1]];
                let face = if cluster == " " {
                    primary
                } else {
                    let script = ScriptFace::family(resolved[w[0]]);
                    fonts.select(
                        primary,
                        stack,
                        400,
                        false,
                        cluster,
                        Around { script, previous },
                    )
                };
                previous = face;
                family_name(fonts.expect(face).family())
            })
            .collect();
        drawn.sort();
        drawn.dedup();
        drawn
    }

    #[test]
    fn script_text_draws_in_the_faces_chromium_draws_with_the_packs_it_requests() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/script-faces.json");
        let measured: Measured = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        let all = pinned_fonts();
        let mut by_packs: std::collections::HashMap<Vec<Pack>, Fonts> = Default::default();
        let mut wrong = Vec::new();
        for row in &measured.rows {
            let stack = FamilyList::parse(if row.stack == "sans" {
                &measured.sans
            } else {
                &measured.mono
            });
            let packs = Pack::needed_by(&row.text);
            let only = by_packs
                .entry(packs.clone())
                .or_insert_with(|| fonts_of(&packs));
            for (fonts, label) in [(&all, "all packs"), (&*only, "its packs")] {
                let drawn = drawn_families(fonts, &stack, &row.text);
                if drawn != row.families {
                    wrong.push(format!(
                        "{:?} {} with {label}: sosie {drawn:?}, chromium {:?}",
                        row.text, row.stack, row.families
                    ));
                }
            }
        }
        assert!(
            wrong.is_empty(),
            "{} of {} rows differ:\n{}",
            wrong.len(),
            measured.rows.len() * 2,
            wrong.join("\n")
        );
    }

    #[test]
    fn script_cover_lists_what_each_script_face_adds_to_the_core_faces() {
        let fonts = pinned_fonts();
        let face = |f| fonts.expect(fonts.matching(f, 400, false).unwrap());
        let core = [Family::NotoSans, Family::LiberationMono].map(face);
        let minus = face(Family::NotoSansCjkCore);
        let tables: Vec<(Pack, Vec<RangeInclusive<char>>)> = SCRIPT_FACES
            .iter()
            .map(|face| {
                let own = fonts.expect(fonts.matching(face.family, 400, false).unwrap());
                let mut ranges: Vec<RangeInclusive<char>> = Vec::new();
                for c in own
                    .font_ref()
                    .charmap()
                    .mappings()
                    .filter(|(_, glyph)| glyph.to_u32() != 0)
                    .filter_map(|(c, _)| char::from_u32(c))
                    .filter(|&c| !c.is_control() && !minus.covers(c))
                    .filter(|&c| !core.iter().all(|f| f.covers(c)))
                {
                    match ranges.last_mut() {
                        Some(r) if *r.end() as u32 + 1 == c as u32 => *r = *r.start()..=c,
                        _ => ranges.push(c..=c),
                    }
                }
                (face.pack, ranges)
            })
            .collect();
        let file = "src/fonts/script_cover.rs";
        if std::env::var_os("SOSIE_BLESS").is_some() {
            let entries: String = tables
                .iter()
                .map(|(pack, ranges)| {
                    let rows: String = ranges
                        .iter()
                        .map(|r| {
                            format!(
                                "            '\\u{{{:x}}}'..='\\u{{{:x}}}',\n",
                                *r.start() as u32,
                                *r.end() as u32
                            )
                        })
                        .collect();
                    format!(
                        "    (\n        Pack::{pack:?},\n        &[\n{rows}        ],\n    ),\n"
                    )
                })
                .collect();
            let source = format!(
                "use super::Pack;\nuse std::ops::RangeInclusive;\n\npub(super) static SCRIPT_COVER: [(Pack, &[RangeInclusive<char>]); {}] = [\n{entries}];\n",
                tables.len()
            );
            std::fs::write(Path::new(env!("CARGO_MANIFEST_DIR")).join(file), source).unwrap();
            return;
        }
        let table: Vec<(Pack, Vec<RangeInclusive<char>>)> = script_cover::SCRIPT_COVER
            .iter()
            .map(|(pack, ranges)| (*pack, ranges.to_vec()))
            .collect();
        assert_eq!(table, tables, "rerun with SOSIE_BLESS=1 to rewrite {file}");
    }
}
