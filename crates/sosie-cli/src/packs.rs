use sosie_core::{FontError, Fonts, Pack};

const EMOJI: &[u8] = include_bytes!("../../../assets/fonts/NotoColorEmoji.ttf");
const CJK: &[u8] = include_bytes!("../../../assets/fonts/NotoSansCJK-Regular.ttc");
const ARABIC: &[u8] = include_bytes!("../../../assets/fonts/NotoSansArabic-Regular.ttf");
const HEBREW: &[u8] = include_bytes!("../../../assets/fonts/NotoSansHebrew-Regular.ttf");

pub fn fonts_for(text: &str) -> Result<Fonts, FontError> {
    let mut fonts = Fonts::new();
    for pack in Pack::needed_by(text) {
        let bytes = match pack {
            Pack::Emoji => EMOJI,
            Pack::Cjk => CJK,
            Pack::Arabic => ARABIC,
            Pack::Hebrew => HEBREW,
            Pack::Core => continue,
        };
        fonts.register_static(bytes)?;
    }
    Ok(fonts)
}
