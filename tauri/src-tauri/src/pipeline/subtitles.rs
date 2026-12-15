//! Word grouping and subtitle files (ports of `transcribe.build_captions` and
//! `media.write_ass / write_srt / write_vtt`).

use std::path::Path;

use crate::error::AppResult;
use crate::media::languages::{display_width, is_spaceless, joiner, text_width};
use crate::models::{Caption, Word};

fn last_char(s: &str) -> Option<char> {
    s.chars().last()
}

fn join_words(words: &[&Word]) -> String {
    let mut text = String::new();
    for (i, w) in words.iter().enumerate() {
        if i > 0 {
            text.push_str(joiner(&words[i - 1].word, &w.word));
        }
        text.push_str(&w.word);
    }
    text
}

/// Group words into short lines that appear exactly when the first word is spoken. Line length
/// is measured in screen columns, so a line of Japanese holds about half as many characters.
pub fn build_captions(words: &[Word]) -> Vec<Caption> {
    build_captions_with(words, 30, 2.2, 0.5)
}

pub fn build_captions_with(words: &[Word], max_chars: usize, max_dur: f64, max_gap: f64) -> Vec<Caption> {
    let mut lines: Vec<Vec<&Word>> = Vec::new();
    for w in words {
        if let Some(cur) = lines.last_mut() {
            let prev = cur[cur.len() - 1];
            let text_len = text_width(&join_words(cur)) + joiner(&prev.word, &w.word).len() + text_width(&w.word);
            // A sentence-closing word may overflow a little so it isn't left alone on a line.
            let closes = last_char(&w.word).is_some_and(|c| ".?!,。？！、".contains(c));
            let prev_last = last_char(&prev.word);
            let breaks = text_len > max_chars + if closes { 8 } else { 0 }
                || w.end - cur[0].start > max_dur + if closes { 0.7 } else { 0.0 }
                || w.start - prev.end > max_gap
                || prev_last.is_some_and(|c| ".?!。？！".contains(c))
                || (prev_last.is_some_and(|c| ",;:、，；：".contains(c)) && cur.len() >= 3);
            if !breaks {
                cur.push(w);
                continue;
            }
        }
        lines.push(vec![w]);
    }

    let round3 = |x: f64| (x * 1000.0).round() / 1000.0;
    let mut captions = Vec::with_capacity(lines.len());
    for (i, line) in lines.iter().enumerate() {
        let start = line[0].start;
        // Hold briefly after the last word, but never overlap the next line.
        let mut end = line[line.len() - 1].end + 0.15;
        if let Some(next) = lines.get(i + 1) {
            end = end.min(next[0].start);
        }
        end = end.max(start + 0.35);
        captions.push(Caption {
            start: round3(start),
            end: round3(end),
            text: join_words(line),
        });
    }
    captions
}

/// Lines for reading a whole transcript: sentences where whisper gave punctuation, otherwise
/// whisper's own segments (`segments`: index of each one's first word) and pauses; short
/// sentences are joined and no line grows past about two rows of text.
pub fn transcript_lines(words: &[Word], segments: &[usize]) -> Vec<Caption> {
    const MAX_COLS: usize = 120;
    // A whisper segment starts a new line once the line has this much text.
    const SEGMENT_COLS: usize = 16;
    // A sentence shorter than this is joined with the next one.
    const MIN_COLS: usize = 40;
    // Past this, a comma ends the line too.
    const SOFT_COLS: usize = 80;
    const MAX_GAP: f64 = 1.5;
    let segment_starts: std::collections::HashSet<usize> = segments.iter().copied().collect();
    let mut lines: Vec<Vec<&Word>> = Vec::new();
    for (i, w) in words.iter().enumerate().filter(|(_, w)| !w.word.trim().is_empty()) {
        if let Some(cur) = lines.last_mut() {
            let prev = cur[cur.len() - 1];
            let width = text_width(&join_words(cur));
            let prev_last = last_char(prev.word.trim_end());
            let breaks = w.start - prev.end > MAX_GAP
                || width + joiner(&prev.word, &w.word).len() + text_width(&w.word) > MAX_COLS
                || (width >= MIN_COLS && prev_last.is_some_and(|c| ".?!。？！".contains(c)))
                || (width >= SOFT_COLS && prev_last.is_some_and(|c| ",;:、，；：".contains(c)))
                || (width >= SEGMENT_COLS && segment_starts.contains(&i));
            if !breaks {
                cur.push(w);
                continue;
            }
        }
        lines.push(vec![w]);
    }
    let round3 = |x: f64| (x * 1000.0).round() / 1000.0;
    lines
        .iter()
        .map(|line| Caption {
            start: round3(line[0].start),
            end: round3(line[line.len() - 1].end),
            text: join_words(line).trim().to_string(),
        })
        .collect()
}

fn ass_time(t: f64) -> String {
    let cs = (t.max(0.0) * 100.0).round() as i64;
    let (h, cs) = (cs / 360_000, cs % 360_000);
    let (m, cs) = (cs / 6000, cs % 6000);
    let (s, cs) = (cs / 100, cs % 100);
    format!("{h}:{m:02}:{s:02}.{cs:02}")
}

fn ass_text(text: &str) -> String {
    text.replace('\\', "/").replace('{', "(").replace('}', ")").replace('\n', " ").trim().to_string()
}

/// Characters that must not start a row (Japanese line-breaking rules, kinsoku).
fn no_row_start(c: char) -> bool {
    "、。，．・：；？！ー」』）】〕〉》ぁぃぅぇぉっゃゅょゎァィゥェォッャュョヮヵヶ…".contains(c)
}

/// libass wraps only at spaces, so a long run of spaceless text (Japanese, Chinese, Thai) would
/// run off the screen. Split such runs into balanced rows of at most `max_cols` columns with `\N`.
fn break_spaceless_runs(text: &str, max_cols: usize) -> String {
    let mut out = String::new();
    for (i, run) in text.split(' ').enumerate() {
        if i > 0 {
            out.push(' ');
        }
        let width = text_width(run);
        if width <= max_cols || !run.chars().any(is_spaceless) {
            out.push_str(run);
            continue;
        }
        let rows = width.div_ceil(max_cols.max(1));
        let target = width.div_ceil(rows);
        let mut row = 0;
        for c in run.chars() {
            if row >= target && is_spaceless(c) && !no_row_start(c) {
                out.push_str("\\N");
                row = 0;
            }
            out.push(c);
            row += display_width(c);
        }
    }
    out
}

fn clock(t: f64, sep: char) -> String {
    let ms = (t.max(0.0) * 1000.0).round() as i64;
    let (h, ms) = (ms / 3_600_000, ms % 3_600_000);
    let (m, ms) = (ms / 60_000, ms % 60_000);
    let (s, ms) = (ms / 1000, ms % 1000);
    format!("{h:02}:{m:02}:{s:02}{sep}{ms:03}")
}

/// Title on top + captions at the bottom in one ASS file sized to the output video.
/// Positions respect the TikTok/Reels/Shorts safe area. Returns false when there is nothing to draw.
pub fn write_ass(
    path: &Path,
    width: u32,
    height: u32,
    duration: f64,
    title: Option<&str>,
    captions: &[Caption],
) -> AppResult<bool> {
    let (w, h) = (width as f64, height as f64);
    let portrait = height > width;
    let unit = w.min(h) / 1080.0;
    let r = |x: f64| x.round() as i64;
    let title_size = r(64.0 * unit);
    let sub_size = r(72.0 * unit);
    let title_margin_v = r(h * if portrait { 0.11 } else { 0.05 });
    let sub_margin_v = r(h * if portrait { 0.24 } else { 0.08 });
    let side = r(w * 0.08);
    // Wide (CJK) characters are about one font size wide; a column is half of that.
    let max_cols = (((w - 2.0 * side as f64) / (sub_size.max(1) as f64 / 2.0)).floor() as usize).max(4);
    // ASS colours are &HAABBGGRR. Title = black text on a white box; captions = white with black outline.
    let header = format!(
        "[Script Info]\nScriptType: v4.00+\nPlayResX: {width}\nPlayResY: {height}\nWrapStyle: 0\nScaledBorderAndShadow: yes\n\n\
[V4+ Styles]\n\
Format: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding\n\
Style: Title,Arial,{title_size},&H00111111,&H00111111,&H00FFFFFF,&H00000000,-1,0,0,0,100,100,0,0,3,{},0,8,{side},{side},{title_margin_v},1\n\
Style: Caption,Arial,{sub_size},&H00FFFFFF,&H00FFFFFF,&H00000000,&H80000000,-1,0,0,0,100,100,0,0,1,{},{},2,{side},{side},{sub_margin_v},1\n\n\
[Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\n",
        r(14.0 * unit),
        r(6.0 * unit),
        r(2.0 * unit),
    );
    let mut events = Vec::new();
    if let Some(title) = title.map(str::trim).filter(|t| !t.is_empty()) {
        events.push(format!("Dialogue: 1,{},{},Title,,0,0,0,,{}", ass_time(0.0), ass_time(duration + 1.0), ass_text(title)));
    }
    for c in captions {
        let text = break_spaceless_runs(&ass_text(&c.text), max_cols);
        if !text.is_empty() && c.end - c.start >= 0.05 {
            events.push(format!("Dialogue: 0,{},{},Caption,,0,0,0,,{text}", ass_time(c.start), ass_time(c.end)));
        }
    }
    if events.is_empty() {
        return Ok(false);
    }
    std::fs::write(path, format!("{header}{}\n", events.join("\n")))?;
    Ok(true)
}

fn sorted_entries(captions: &[Caption]) -> Vec<(f64, f64, String)> {
    let mut entries: Vec<(f64, f64, String)> = captions
        .iter()
        .map(|c| (c.start, c.end, c.text.trim().to_string()))
        .filter(|(s, e, t)| e - s >= 0.05 && !t.is_empty())
        .collect();
    entries.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    entries
}

pub fn srt_string(captions: &[Caption]) -> Option<String> {
    let entries = sorted_entries(captions);
    if entries.is_empty() {
        return None;
    }
    let mut out = String::new();
    for (i, (s, e, text)) in entries.iter().enumerate() {
        out.push_str(&format!("{}\n{} --> {}\n{text}\n\n", i + 1, clock(*s, ','), clock(*e, ',')));
    }
    Some(out)
}

pub fn vtt_string(captions: &[Caption]) -> Option<String> {
    let entries = sorted_entries(captions);
    if entries.is_empty() {
        return None;
    }
    let mut out = String::from("WEBVTT\n\n");
    for (i, (s, e, text)) in entries.iter().enumerate() {
        out.push_str(&format!("{}\n{} --> {}\n{text}\n\n", i + 1, clock(*s, '.'), clock(*e, '.')));
    }
    Some(out)
}

pub fn write_srt(captions: &[Caption], path: &Path) -> AppResult<bool> {
    match srt_string(captions) {
        Some(text) => {
            std::fs::write(path, text)?;
            Ok(true)
        }
        None => Ok(false),
    }
}

pub fn write_vtt(captions: &[Caption], path: &Path) -> AppResult<bool> {
    match vtt_string(captions) {
        Some(text) => {
            std::fs::write(path, text)?;
            Ok(true)
        }
        None => Ok(false),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(start: f64, end: f64, word: &str) -> Word {
        Word { start, end, word: word.into() }
    }

    /// Words spoken back to back, 0.3 s each.
    fn spoken(text: &str, from: f64) -> Vec<Word> {
        text.split(' ').enumerate().map(|(i, t)| w(from + i as f64 * 0.3, from + i as f64 * 0.3 + 0.25, t)).collect()
    }

    #[test]
    fn transcript_lines_follow_sentences_and_pauses() {
        let mut words = spoken("Ya. Pada tahun 1957, sebuah sinyal aneh muncul dari luar angkasa. Sinyal itu", 0.0);
        // A long pause starts a new line even mid-sentence.
        words.extend(spoken("tertangkap di seluruh dunia", 10.0));
        let lines = transcript_lines(&words, &[]);
        let text: Vec<&str> = lines.iter().map(|l| l.text.as_str()).collect();
        // "Ya." is too short to stand alone, so it joins the next sentence.
        assert_eq!(text, ["Ya. Pada tahun 1957, sebuah sinyal aneh muncul dari luar angkasa.", "Sinyal itu", "tertangkap di seluruh dunia"]);
        assert_eq!((lines[0].start, lines[1].start, lines[2].start), (0.0, 3.3, 10.0));
        assert_eq!(lines[2].end, 11.15);
    }

    #[test]
    fn transcript_lines_stay_short_without_punctuation() {
        // Unpunctuated speech (lyrics, fast talk): no line wider than 120 columns.
        let text = vec!["kata"; 100].join(" ");
        let lines = transcript_lines(&spoken(&text, 0.0), &[]);
        assert!(lines.len() >= 4);
        assert!(lines.iter().all(|l| text_width(&l.text) <= 120), "{lines:?}");
        assert_eq!(lines.iter().map(|l| l.text.split(' ').count()).sum::<usize>(), 100);
        // Japanese is joined without spaces and measured at two columns a character.
        let ja: Vec<Word> = "鳥名前を呼ぶ".chars().enumerate().map(|(i, c)| w(i as f64 * 0.2, i as f64 * 0.2 + 0.2, &c.to_string())).collect();
        assert_eq!(transcript_lines(&ja, &[])[0].text, "鳥名前を呼ぶ");
    }

    #[test]
    fn transcript_lines_follow_whisper_segments_in_lyrics() {
        // Sung lines with no punctuation and no pause between them (real small-model output).
        let mut words = Vec::new();
        let mut segments = Vec::new();
        let mut t = 9.8;
        for line in ["のどとったセイバーには", "はじめて知る感情を忘れ", "憧れもキスもすべて今"] {
            segments.push(words.len());
            for c in line.chars() {
                words.push(w(t, t + 0.4, &c.to_string()));
                t += 0.4;
            }
        }
        let text: Vec<String> = transcript_lines(&words, &segments).into_iter().map(|l| l.text).collect();
        assert_eq!(text, ["のどとったセイバーには", "はじめて知る感情を忘れ", "憧れもキスもすべて今"]);
        // A segment that is only a word or two stays with the line before it.
        let words = spoken("Oke. Jadi begini", 0.0);
        assert_eq!(transcript_lines(&words, &[0, 1]).len(), 1);
        // Whisper often stamps a segment's first words with one time; only the first word
        // starts the segment.
        let mut words = spoken("Pada tahun 1957 sinyal aneh muncul dari luar angkasa", 0.0);
        for w in &mut words[..4] {
            (w.start, w.end) = (0.0, 0.0);
        }
        assert_eq!(transcript_lines(&words, &[0]).len(), 1);
    }

    #[test]
    fn groups_words_and_breaks_on_sentence_end_and_gaps() {
        let words = vec![
            w(0.0, 0.3, "Halo"),
            w(0.35, 0.6, "semuanya."),
            w(0.7, 1.0, "Hari"),
            w(1.05, 1.3, "ini"),
            w(2.5, 2.8, "kita"),
        ];
        let caps = build_captions(&words);
        let texts: Vec<&str> = caps.iter().map(|c| c.text.as_str()).collect();
        assert_eq!(texts, vec!["Halo semuanya.", "Hari ini", "kita"]);
        assert_eq!(caps[0].end, 0.7, "held until the next line starts");
        assert!(caps[1].end <= 2.5);
    }

    #[test]
    fn long_lines_wrap_at_max_chars() {
        let words: Vec<Word> = (0..12).map(|i| w(i as f64 * 0.2, i as f64 * 0.2 + 0.15, "panjang")).collect();
        let caps = build_captions(&words);
        assert!(caps.len() >= 3);
        assert!(caps.iter().all(|c| c.text.chars().count() <= 38), "{caps:?}");
    }

    #[test]
    fn minimum_display_time() {
        let caps = build_captions(&[w(1.0, 1.05, "ok")]);
        assert!((caps[0].end - caps[0].start - 0.35).abs() < 1e-9);
    }

    #[test]
    fn srt_and_vtt_format() {
        let caps = vec![
            Caption { start: 3661.5, end: 3662.25, text: " b ".into() },
            Caption { start: 0.0, end: 1.0, text: "a".into() },
            Caption { start: 2.0, end: 2.01, text: "too short".into() },
        ];
        let srt = srt_string(&caps).unwrap();
        assert_eq!(srt, "1\n00:00:00,000 --> 00:00:01,000\na\n\n2\n01:01:01,500 --> 01:01:02,250\nb\n\n");
        let vtt = vtt_string(&caps).unwrap();
        assert!(vtt.starts_with("WEBVTT\n\n1\n00:00:00.000 --> 00:00:01.000\na\n"));
        assert_eq!(srt_string(&[]), None);
    }

    #[test]
    fn ass_contains_title_and_escaped_captions() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("c.ass");
        let caps = vec![Caption { start: 0.5, end: 1.5, text: "{bold} a\\b".into() }];
        assert!(write_ass(&path, 1080, 1920, 10.0, Some("Judul"), &caps).unwrap());
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("PlayResX: 1080\nPlayResY: 1920"));
        assert!(text.contains("Dialogue: 1,0:00:00.00,0:00:11.00,Title,,0,0,0,,Judul"));
        assert!(text.contains("Caption,,0,0,0,,(bold) a/b"));
        assert!(text.contains("Style: Caption,Arial,72,"));
        assert!(!write_ass(&path, 1080, 1920, 10.0, Some("  "), &[]).unwrap());
    }

    #[test]
    fn japanese_joins_without_spaces_and_wraps_by_width() {
        // Tokens as whisper.cpp splits 恥じはように名前を呼ぶ, one word each.
        let toks = ["恥", "じ", "は", "ように", "名", "前", "を", "呼", "ぶ", "。"];
        let words: Vec<Word> = toks.iter().enumerate().map(|(i, t)| w(i as f64 * 0.2, i as f64 * 0.2 + 0.2, t)).collect();
        let caps = build_captions_with(&words, 30, 5.0, 0.5);
        assert_eq!(caps.len(), 1);
        assert_eq!(caps[0].text, "恥じはように名前を呼ぶ。");
        // 30 columns hold 15 wide characters, so 20 of them make two lines.
        let many: Vec<Word> = (0..20).map(|i| w(i as f64 * 0.1, i as f64 * 0.1 + 0.1, "あ")).collect();
        let caps = build_captions_with(&many, 30, 10.0, 0.5);
        assert_eq!(caps.iter().map(|c| c.text.chars().count()).collect::<Vec<_>>(), vec![15, 5]);
        // Mixed scripts keep a space between a Latin word and Japanese.
        let mixed = [w(0.0, 0.3, "YouTube"), w(0.3, 0.5, "で"), w(0.5, 0.7, "見")];
        assert_eq!(build_captions_with(&mixed, 30, 5.0, 0.5)[0].text, "YouTube で見");
    }

    #[test]
    fn long_spaceless_runs_get_balanced_rows() {
        assert_eq!(break_spaceless_runs("恥じはように名前を呼ぶ", 12), "恥じはように\\N名前を呼ぶ");
        // Kinsoku: a row never starts with 。 or a small kana.
        let broken = break_spaceless_runs("あいうえおかきくけこ。さしすせそっ", 12);
        assert!(broken.split("\\N").skip(1).all(|row| !row.starts_with(['。', 'っ'])), "{broken}");
        // Latin text and short runs are left to libass.
        assert_eq!(break_spaceless_runs("a very long english caption that libass wraps", 12), "a very long english caption that libass wraps");
        assert_eq!(break_spaceless_runs("名前", 12), "名前");
    }

    #[test]
    fn ass_time_format() {
        assert_eq!(ass_time(3723.456), "1:02:03.46");
        assert_eq!(ass_time(-1.0), "0:00:00.00");
    }
}
