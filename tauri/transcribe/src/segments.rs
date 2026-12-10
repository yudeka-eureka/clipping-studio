//! whisper-cli's live output and the transcript files written from it.

use std::path::Path;

use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Segment {
    pub start: f64,
    pub end: f64,
    pub text: String,
}

/// `[00:01:02.340 --> 00:01:05.000]   text`, as whisper-cli prints each finished segment.
pub fn parse_line(line: &str) -> Option<Segment> {
    let rest = line.trim_start().strip_prefix('[')?;
    let (times, text) = rest.split_once(']')?;
    let (a, b) = times.split_once("-->")?;
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    Some(Segment { start: parse_time(a.trim())?, end: parse_time(b.trim())?, text: text.to_string() })
}

/// `HH:MM:SS.mmm` (also `,` as the decimal separator) to seconds.
pub fn parse_time(s: &str) -> Option<f64> {
    let mut parts = s.split(':');
    let (h, m, sec) = (parts.next()?, parts.next()?, parts.next()?);
    if parts.next().is_some() {
        return None;
    }
    let h: f64 = h.parse().ok()?;
    let m: f64 = m.parse().ok()?;
    let sec: f64 = sec.replace(',', ".").parse().ok()?;
    Some(h * 3600.0 + m * 60.0 + sec)
}

/// `auto-detected language: ms (p = 0.61)`; whisper often hears Indonesian as Malay, so `ms`
/// becomes `id` (the same correction the desktop app makes).
pub fn detected_language(line: &str) -> Option<(String, Option<f64>)> {
    let rest = line.split("auto-detected language:").nth(1)?;
    let code: String = rest.trim_start().chars().take_while(|c| c.is_ascii_alphabetic()).collect();
    if code.is_empty() {
        return None;
    }
    let p = rest.split("p =").nth(1).and_then(|p| p.trim().trim_end_matches(')').trim().parse().ok());
    Some((if code == "ms" { "id".into() } else { code }, p))
}

/// `whisper_print_progress_callback: progress =  45%` to 0.45.
pub fn progress(line: &str) -> Option<f64> {
    let pct: f64 = line.split("progress =").nth(1)?.trim().trim_end_matches('%').trim().parse().ok()?;
    Some((pct / 100.0).clamp(0.0, 1.0))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum Format {
    Txt,
    Srt,
    Vtt,
    Json,
}

impl Format {
    /// From the output file's extension; plain text for anything else.
    pub fn from_path(path: &Path) -> Format {
        match path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).as_deref() {
            Some("srt") => Format::Srt,
            Some("vtt") => Format::Vtt,
            Some("json") => Format::Json,
            _ => Format::Txt,
        }
    }
}

/// `HH:MM:SS` + `sep` + milliseconds.
pub fn clock(t: f64, sep: char) -> String {
    let ms = (t.max(0.0) * 1000.0).round() as u64;
    format!("{:02}:{:02}:{:02}{sep}{:03}", ms / 3_600_000, ms / 60_000 % 60, ms / 1000 % 60, ms % 1000)
}

/// Short clock for messages: `3:21` or `1:02:03`.
pub fn short_clock(t: f64) -> String {
    let s = t.max(0.0).round() as u64;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

pub struct Meta<'a> {
    pub language: Option<&'a str>,
    pub translated: bool,
    /// False when the run was stopped before whisper finished.
    pub complete: bool,
}

pub fn render(format: Format, segments: &[Segment], meta: &Meta) -> String {
    match format {
        Format::Txt => segments.iter().map(|s| format!("{}\n", s.text)).collect(),
        Format::Srt => segments
            .iter()
            .enumerate()
            .map(|(i, s)| format!("{}\n{} --> {}\n{}\n\n", i + 1, clock(s.start, ','), clock(s.end, ','), s.text))
            .collect(),
        Format::Vtt => {
            let mut out = String::from("WEBVTT\n\n");
            for s in segments {
                out.push_str(&format!("{} --> {}\n{}\n\n", clock(s.start, '.'), clock(s.end, '.'), s.text));
            }
            out
        }
        Format::Json => {
            let value = serde_json::json!({
                "language": meta.language,
                "translated": meta.translated,
                "complete": meta.complete,
                "segments": segments,
            });
            format!("{}\n", serde_json::to_string_pretty(&value).unwrap_or_default())
        }
    }
}

/// Write through a temporary file so a crash never leaves half a transcript.
pub fn write(path: &Path, body: &str) -> std::io::Result<()> {
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".part");
    std::fs::write(&tmp, body)?;
    std::fs::rename(&tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_whisper_cli_lines() {
        assert_eq!(
            parse_line("[00:01:02.340 --> 00:01:05.000]   untuk teknologi antariksa"),
            Some(Segment { start: 62.34, end: 65.0, text: "untuk teknologi antariksa".into() })
        );
        assert_eq!(parse_line("[01:00:00.000 --> 01:00:01.500]  恥じはように").unwrap().start, 3600.0);
        assert_eq!(parse_line("[00:00:00.000 --> 00:00:01.000]   "), None);
        assert_eq!(parse_line("whisper_init_from_file: loading model"), None);
        assert_eq!(parse_line("[BLANK_AUDIO]"), None);
    }

    #[test]
    fn reads_language_and_progress() {
        assert_eq!(
            detected_language("whisper_full_with_state: auto-detected language: ja (p = 0.996163)"),
            Some(("ja".into(), Some(0.996163)))
        );
        assert_eq!(detected_language("auto-detected language: ms (p = 0.61)").unwrap().0, "id");
        assert_eq!(detected_language("nothing"), None);
        assert_eq!(progress("whisper_print_progress_callback: progress =  45%"), Some(0.45));
        assert_eq!(progress("main: processing"), None);
    }

    #[test]
    fn writes_every_format() {
        let segs = vec![
            Segment { start: 0.0, end: 1.5, text: "Halo".into() },
            Segment { start: 61.25, end: 3725.0, text: "名前を呼ぶ".into() },
        ];
        let meta = Meta { language: Some("ja"), translated: false, complete: false };
        assert_eq!(render(Format::Txt, &segs, &meta), "Halo\n名前を呼ぶ\n");
        assert_eq!(
            render(Format::Srt, &segs, &meta),
            "1\n00:00:00,000 --> 00:00:01,500\nHalo\n\n2\n00:01:01,250 --> 01:02:05,000\n名前を呼ぶ\n\n"
        );
        assert!(render(Format::Vtt, &segs, &meta).starts_with("WEBVTT\n\n00:00:00.000 --> 00:00:01.500\nHalo\n"));
        let json: serde_json::Value = serde_json::from_str(&render(Format::Json, &segs, &meta)).unwrap();
        assert_eq!(json["complete"], false);
        assert_eq!(json["language"], "ja");
        assert_eq!(json["segments"][1]["text"], "名前を呼ぶ");
        assert_eq!(Format::from_path(Path::new("a/b.SRT")), Format::Srt);
        assert_eq!(Format::from_path(Path::new("notes")), Format::Txt);
        assert_eq!((short_clock(201.0), short_clock(3723.4)), ("3:21".into(), "1:02:03".into()));
    }

    #[test]
    fn write_is_atomic() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("out.srt");
        write(&path, "x").unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "x");
        assert!(!dir.path().join("out.srt.part").exists());
    }
}
