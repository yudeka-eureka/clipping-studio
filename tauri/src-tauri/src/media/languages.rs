//! Languages whisper.cpp understands (its own codes, e.g. `jw` for Javanese), and the small bit
//! of script knowledge subtitles need: which scripts write words without spaces between them.

/// `auto` plus every whisper.cpp language: the most used first, then alphabetical.
pub const SPOKEN_LANGUAGES: &[(&str, &str)] = &[
    ("auto", "Otomatis"),
    ("id", "Indonesia"),
    ("en", "English"),
    ("ja", "Japanese"),
    ("ko", "Korean"),
    ("zh", "Chinese"),
    ("yue", "Cantonese"),
    ("ms", "Malay"),
    ("jw", "Javanese"),
    ("su", "Sundanese"),
    ("th", "Thai"),
    ("vi", "Vietnamese"),
    ("tl", "Tagalog"),
    ("hi", "Hindi"),
    ("ar", "Arabic"),
    ("es", "Spanish"),
    ("pt", "Portuguese"),
    ("fr", "French"),
    ("de", "German"),
    ("ru", "Russian"),
    ("af", "Afrikaans"),
    ("sq", "Albanian"),
    ("am", "Amharic"),
    ("hy", "Armenian"),
    ("as", "Assamese"),
    ("az", "Azerbaijani"),
    ("ba", "Bashkir"),
    ("eu", "Basque"),
    ("be", "Belarusian"),
    ("bn", "Bengali"),
    ("bs", "Bosnian"),
    ("br", "Breton"),
    ("bg", "Bulgarian"),
    ("ca", "Catalan"),
    ("hr", "Croatian"),
    ("cs", "Czech"),
    ("da", "Danish"),
    ("nl", "Dutch"),
    ("et", "Estonian"),
    ("fo", "Faroese"),
    ("fi", "Finnish"),
    ("gl", "Galician"),
    ("ka", "Georgian"),
    ("el", "Greek"),
    ("gu", "Gujarati"),
    ("ht", "Haitian Creole"),
    ("ha", "Hausa"),
    ("haw", "Hawaiian"),
    ("he", "Hebrew"),
    ("hu", "Hungarian"),
    ("is", "Icelandic"),
    ("it", "Italian"),
    ("kn", "Kannada"),
    ("kk", "Kazakh"),
    ("km", "Khmer"),
    ("lo", "Lao"),
    ("la", "Latin"),
    ("lv", "Latvian"),
    ("ln", "Lingala"),
    ("lt", "Lithuanian"),
    ("lb", "Luxembourgish"),
    ("mk", "Macedonian"),
    ("mg", "Malagasy"),
    ("ml", "Malayalam"),
    ("mt", "Maltese"),
    ("mi", "Maori"),
    ("mr", "Marathi"),
    ("mn", "Mongolian"),
    ("my", "Myanmar"),
    ("ne", "Nepali"),
    ("no", "Norwegian"),
    ("nn", "Nynorsk"),
    ("oc", "Occitan"),
    ("ps", "Pashto"),
    ("fa", "Persian"),
    ("pl", "Polish"),
    ("pa", "Punjabi"),
    ("ro", "Romanian"),
    ("sa", "Sanskrit"),
    ("sr", "Serbian"),
    ("sn", "Shona"),
    ("sd", "Sindhi"),
    ("si", "Sinhala"),
    ("sk", "Slovak"),
    ("sl", "Slovenian"),
    ("so", "Somali"),
    ("sw", "Swahili"),
    ("sv", "Swedish"),
    ("tg", "Tajik"),
    ("ta", "Tamil"),
    ("tt", "Tatar"),
    ("te", "Telugu"),
    ("bo", "Tibetan"),
    ("tr", "Turkish"),
    ("tk", "Turkmen"),
    ("uk", "Ukrainian"),
    ("ur", "Urdu"),
    ("uz", "Uzbek"),
    ("cy", "Welsh"),
    ("yi", "Yiddish"),
    ("yo", "Yoruba"),
];

/// Languages subtitles can be written in (every spoken language except `auto`).
pub fn subtitle_languages() -> &'static [(&'static str, &'static str)] {
    &SPOKEN_LANGUAGES[1..]
}

pub fn is_spoken(code: &str) -> bool {
    SPOKEN_LANGUAGES.iter().any(|(c, _)| *c == code)
}

/// English name for prompts ("Japanese"); `None` for unknown codes and `auto`.
pub fn name(code: &str) -> Option<&'static str> {
    match code {
        "id" => Some("Indonesian"),
        _ => subtitle_languages().iter().find(|(c, _)| *c == code).map(|(_, n)| *n),
    }
}

/// Characters of scripts that put no spaces between words (Chinese, Japanese, Thai, Lao, Khmer,
/// Myanmar, Tibetan), including their full-width punctuation. Korean uses spaces, so Hangul is
/// not here.
pub fn is_spaceless(c: char) -> bool {
    matches!(c as u32,
        0x0E00..=0x0EFF      // Thai, Lao
        | 0x0F00..=0x0FFF    // Tibetan
        | 0x1000..=0x109F    // Myanmar
        | 0x1780..=0x17FF    // Khmer
        | 0x2E80..=0x2FDF    // CJK radicals
        | 0x3000..=0x303F    // CJK symbols and punctuation
        | 0x3040..=0x30FF    // Hiragana, Katakana
        | 0x31F0..=0x31FF    // Katakana extensions
        | 0x3400..=0x4DBF    // CJK extension A
        | 0x4E00..=0x9FFF    // CJK unified ideographs
        | 0xF900..=0xFAFF    // CJK compatibility ideographs
        | 0xFF01..=0xFF9F    // full-width punctuation and half-width katakana
        | 0x20000..=0x2FA1F) // CJK extensions B and later
}

/// Columns a character takes on screen: East Asian wide characters count double.
pub fn display_width(c: char) -> usize {
    let wide = matches!(c as u32,
        0x1100..=0x115F       // Hangul Jamo
        | 0x2E80..=0x303E     // CJK radicals, symbols and punctuation
        | 0x3041..=0x33FF     // kana, CJK compatibility
        | 0x3400..=0x4DBF
        | 0x4E00..=0x9FFF
        | 0xA960..=0xA97F
        | 0xAC00..=0xD7A3     // Hangul syllables
        | 0xF900..=0xFAFF
        | 0xFE30..=0xFE4F
        | 0xFF00..=0xFF60     // full-width forms
        | 0xFFE0..=0xFFE6
        | 0x20000..=0x3FFFD);
    if wide { 2 } else { 1 }
}

pub fn text_width(text: &str) -> usize {
    text.chars().map(display_width).sum()
}

/// What goes between two words when they are joined into a line: nothing inside a spaceless
/// script, a space everywhere else.
pub fn joiner(prev: &str, next: &str) -> &'static str {
    let tight = prev.chars().last().is_some_and(is_spaceless) && next.chars().next().is_some_and(is_spaceless);
    if tight { "" } else { " " }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn list_matches_whisper_cpp() {
        // whisper.cpp v1.9.6 knows 100 languages; plus `auto`.
        assert_eq!(SPOKEN_LANGUAGES.len(), 101);
        let mut codes: Vec<&str> = SPOKEN_LANGUAGES.iter().map(|(c, _)| *c).collect();
        codes.sort_unstable();
        codes.dedup();
        assert_eq!(codes.len(), 101, "no duplicate codes");
        assert!(is_spoken("jw") && is_spoken("yue") && !is_spoken("jv"));
        assert_eq!(subtitle_languages()[0].0, "id");
        assert_eq!(name("ja"), Some("Japanese"));
        assert_eq!(name("id"), Some("Indonesian"));
        assert_eq!(name("auto"), None);
    }

    #[test]
    fn scripts_and_widths() {
        for c in ['恥', 'は', 'カ', '。', '！', 'ก', '中'] {
            assert!(is_spaceless(c), "{c}");
        }
        for c in ['a', 'é', '한', ' ', '1'] {
            assert!(!is_spaceless(c), "{c}");
        }
        assert_eq!(text_width("abc"), 3);
        assert_eq!(text_width("名前を"), 6);
        assert_eq!(text_width("한국"), 4);
        assert_eq!(joiner("名", "前"), "");
        assert_eq!(joiner("呼ぶ。", "憧"), "");
        assert_eq!(joiner("YouTube", "で"), " ");
        assert_eq!(joiner("hello", "world"), " ");
    }
}
