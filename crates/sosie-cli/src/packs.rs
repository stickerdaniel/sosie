use sosie_core::{FontError, Fonts, Pack};

const EMOJI: &[u8] = include_bytes!("../../../assets/fonts/NotoColorEmoji.ttf");
const CJK: &[u8] = include_bytes!("../../../assets/fonts/NotoSansCJK-Regular.ttc");
const ARABIC: &[u8] = include_bytes!("../../../assets/fonts/NotoSansArabic-Regular.ttf");
const HEBREW: &[u8] = include_bytes!("../../../assets/fonts/NotoSansHebrew-Regular.ttf");
const SANS_ITALIC: &[u8] = include_bytes!("../../../assets/fonts/NotoSans-Italic.ttf");
const SANS_BOLD_ITALIC: &[u8] = include_bytes!("../../../assets/fonts/NotoSans-BoldItalic.ttf");
const MONO_ITALIC: &[u8] = include_bytes!("../../../assets/fonts/LiberationMono-Italic.ttf");
const MONO_BOLD_ITALIC: &[u8] =
    include_bytes!("../../../assets/fonts/LiberationMono-BoldItalic.ttf");
const ARMENIAN: &[u8] = include_bytes!("../../../assets/fonts/NotoSansArmenian-Regular.ttf");
const BENGALI: &[u8] = include_bytes!("../../../assets/fonts/NotoSansBengali-Regular.ttf");
const DEVANAGARI: &[u8] = include_bytes!("../../../assets/fonts/NotoSansDevanagari-Regular.ttf");
const GEORGIAN: &[u8] = include_bytes!("../../../assets/fonts/NotoSansGeorgian-Regular.ttf");
const KHMER: &[u8] = include_bytes!("../../../assets/fonts/NotoSansKhmer-Regular.ttf");
const LAO: &[u8] = include_bytes!("../../../assets/fonts/NotoSansLao-Regular.ttf");
const TAMIL: &[u8] = include_bytes!("../../../assets/fonts/NotoSansTamil-Regular.ttf");
const THAI: &[u8] = include_bytes!("../../../assets/fonts/NotoSansThai-Regular.ttf");
const THAI_WORDS: &[u8] = include_bytes!("../../../assets/chromium/icu/thaidict.dict");
const LAO_WORDS: &[u8] = include_bytes!("../../../assets/chromium/icu/laodict.dict");
const KHMER_WORDS: &[u8] = include_bytes!("../../../assets/chromium/icu/khmerdict.dict");
const BURMESE_WORDS: &[u8] = include_bytes!("../../../assets/chromium/icu/burmesedict.dict");

fn built_in(pack: Pack) -> Option<&'static [u8]> {
    Some(match pack {
        Pack::Emoji => EMOJI,
        Pack::Cjk => CJK,
        Pack::Arabic => ARABIC,
        Pack::Hebrew => HEBREW,
        Pack::SansItalic => SANS_ITALIC,
        Pack::SansBoldItalic => SANS_BOLD_ITALIC,
        Pack::MonoItalic => MONO_ITALIC,
        Pack::MonoBoldItalic => MONO_BOLD_ITALIC,
        Pack::ThaiWords => THAI_WORDS,
        Pack::LaoWords => LAO_WORDS,
        Pack::KhmerWords => KHMER_WORDS,
        Pack::BurmeseWords => BURMESE_WORDS,
        Pack::Armenian => ARMENIAN,
        Pack::Bengali => BENGALI,
        Pack::Devanagari => DEVANAGARI,
        Pack::Georgian => GEORGIAN,
        Pack::Khmer => KHMER,
        Pack::Lao => LAO,
        Pack::Tamil => TAMIL,
        Pack::Thai => THAI,
        Pack::Core => return None,
    })
}

pub fn fonts_for(packs: Vec<Pack>) -> Result<Fonts, FontError> {
    let mut fonts = Fonts::new();
    for pack in packs {
        if let Some(data) = built_in(pack) {
            fonts.register_trusted(pack, data)?;
        }
    }
    Ok(fonts)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_built_in_file_is_the_pinned_file_of_its_pack() {
        for pack in Pack::LAZY {
            let data = built_in(pack).unwrap();
            assert_eq!(Fonts::new().register_static(data), Ok(pack));
        }
    }
}
