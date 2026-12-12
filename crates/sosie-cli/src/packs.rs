use sosie_core::{FontError, Fonts, Pack};

const EMOJI: &[u8] = include_bytes!("../../../assets/fonts/NotoColorEmoji.ttf");
const CJK: &[u8] = include_bytes!("../../../assets/fonts/NotoSansCJK-Regular.ttc");
const ARABIC: &[u8] = include_bytes!("../../../assets/fonts/NotoSansArabic-Regular.ttf");
const HEBREW: &[u8] = include_bytes!("../../../assets/fonts/NotoSansHebrew-Regular.ttf");
const MONO_ITALIC: &[u8] = include_bytes!("../../../assets/fonts/LiberationMono-Italic.ttf");
const MONO_BOLD_ITALIC: &[u8] =
    include_bytes!("../../../assets/fonts/LiberationMono-BoldItalic.ttf");
const THAI_WORDS: &[u8] = include_bytes!("../../../assets/chromium/icu/thaidict.dict");
const LAO_WORDS: &[u8] = include_bytes!("../../../assets/chromium/icu/laodict.dict");

pub fn fonts_for(packs: Vec<Pack>) -> Result<Fonts, FontError> {
    let mut fonts = Fonts::new();
    for pack in packs {
        let bytes = match pack {
            Pack::Emoji => EMOJI,
            Pack::Cjk => CJK,
            Pack::Arabic => ARABIC,
            Pack::Hebrew => HEBREW,
            Pack::MonoItalic => MONO_ITALIC,
            Pack::MonoBoldItalic => MONO_BOLD_ITALIC,
            Pack::ThaiWords => THAI_WORDS,
            Pack::LaoWords => LAO_WORDS,
            Pack::Core => continue,
        };
        fonts.register_static(bytes)?;
    }
    Ok(fonts)
}
