//! Word grouping and subtitle files (ports of `transcribe.build_captions` and
//! `media.write_ass / write_srt / write_vtt`).

use std::path::Path;

use crate::error::AppResult;
use crate::models::{Caption, Word};

fn last_char(s: &str) -> Option<char> {
    s.chars().last()
}

/// Group words into short lines that appear exactly when the first word is spoken.
pub fn build_captions(words: &[Word]) -> Vec<Caption> {
    build_captions_with(words, 30, 2.2, 0.5)
}

pub fn build_captions_with(words: &[Word], max_chars: usize, max_dur: f64, max_gap: f64) -> Vec<Caption> {
    let mut lines: Vec<Vec<&Word>> = Vec::new();
    for w in words {
        if let Some(cur) = lines.last_mut() {
            let joined_len: usize =
                cur.iter().map(|x| x.word.chars().count()).sum::<usize>() + cur.len().saturating_sub(1);
            let text_len = joined_len + 1 + w.word.chars().count();
            let prev = cur[cur.len() - 1];
            // A sentence-closing word may overflow a little so it isn't left alone on a line.
            let closes = last_char(&w.word).is_some_and(|c| ".?!,".contains(c));
            let prev_last = last_char(&prev.word);
            let breaks = text_len > max_chars + if closes { 8 } else { 0 }
                || w.end - cur[0].start > max_dur + if closes { 0.7 } else { 0.0 }
                || w.start - prev.end > max_gap
                || prev_last.is_some_and(|c| ".?!".contains(c))
                || (prev_last.is_some_and(|c| ",;:".contains(c)) && cur.len() >= 3);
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
            text: line.iter().map(|w| w.word.as_str()).collect::<Vec<_>>().join(" "),
        });
    }
    captions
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
        let text = ass_text(&c.text);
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
    fn ass_time_format() {
        assert_eq!(ass_time(3723.456), "1:02:03.46");
        assert_eq!(ass_time(-1.0), "0:00:00.00");
    }
}
