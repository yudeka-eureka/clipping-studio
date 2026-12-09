//! Tighten clips by cutting silent pauses (port of `backend/app/silence.py`).
//!
//! Pause sources, best first:
//! - Whisper word timestamps (robust against music and background noise), or
//! - audio energy, when subtitles are off or no transcript exists.
//!
//! The result is the list of kept segments, in seconds relative to the clip start.

use crate::models::{Caption, Word};

/// Pauses shorter than this stay (natural speech rhythm).
pub const MIN_PAUSE: f64 = 0.5;
/// Breathing room kept before and after speech.
pub const PAD: f64 = 0.12;
/// Energy analysis window (seconds).
pub const FRAME: f64 = 0.02;

pub type Segment = (f64, f64);

fn round3(x: f64) -> f64 {
    (x * 1000.0).round() / 1000.0
}

/// numpy's default (linear) percentile.
fn percentile(values: &[f64], pct: f64) -> f64 {
    if values.is_empty() {
        return 0.0;
    }
    let mut sorted = values.to_vec();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let rank = pct / 100.0 * (sorted.len() - 1) as f64;
    let lo = rank.floor() as usize;
    let hi = rank.ceil() as usize;
    sorted[lo] + (sorted[hi] - sorted[lo]) * (rank - lo as f64)
}

/// Spans where the audio is loud relative to its own speech level.
pub fn voiced_from_audio(audio: &[f32], sample_rate: u32) -> Vec<Segment> {
    let n = (sample_rate as f64 * FRAME) as usize;
    if n == 0 {
        return Vec::new();
    }
    let frames = audio.len() / n;
    if frames == 0 {
        return Vec::new();
    }
    let db: Vec<f64> = audio[..frames * n]
        .chunks(n)
        .map(|chunk| {
            let mean_sq = chunk.iter().map(|s| (*s as f64) * (*s as f64)).sum::<f64>() / n as f64;
            20.0 * (mean_sq + 1e-12).sqrt().log10()
        })
        .collect();
    let speech_level = percentile(&db, 90.0);
    let threshold = (speech_level - 24.0).max(-60.0);
    let mut spans = Vec::new();
    let mut start: Option<usize> = None;
    for (i, level) in db.iter().enumerate() {
        let voiced = *level > threshold;
        match (voiced, start) {
            (true, None) => start = Some(i),
            (false, Some(s)) => {
                spans.push((s as f64 * FRAME, i as f64 * FRAME));
                start = None;
            }
            _ => {}
        }
    }
    if let Some(s) = start {
        spans.push((s as f64 * FRAME, frames as f64 * FRAME));
    }
    // Drop very short pops.
    spans.into_iter().filter(|(s, e)| e - s >= 0.06).collect()
}

/// Kept segments, or `None` when there is no meaningful pause to remove.
pub fn keep_segments(
    duration: f64,
    words: Option<&[Word]>,
    clip_start: f64,
    audio: Option<(&[f32], u32)>,
) -> Option<Vec<Segment>> {
    let raw: Vec<Segment> = match (words, audio) {
        (Some(words), _) if !words.is_empty() => {
            words.iter().map(|w| (w.start - clip_start, w.end - clip_start)).collect()
        }
        (_, Some((samples, sr))) if !samples.is_empty() => voiced_from_audio(samples, sr),
        _ => return None,
    };
    let mut spans: Vec<Segment> = raw
        .into_iter()
        .filter(|(s, e)| *e > 0.0 && *s < duration)
        .map(|(s, e)| (s.max(0.0), e.min(duration)))
        .collect();
    spans.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    if spans.is_empty() {
        return None;
    }

    let mut merged: Vec<Segment> = Vec::new();
    for (s, e) in spans {
        match merged.last_mut() {
            Some(last) if s - last.1 < MIN_PAUSE => last.1 = last.1.max(e),
            _ => merged.push((s, e)),
        }
    }
    let mut segments: Vec<Segment> = Vec::new();
    for (s, e) in merged {
        let (s, e) = ((s - PAD).max(0.0), (e + PAD).min(duration));
        match segments.last_mut() {
            Some(last) if s <= last.1 => last.1 = e,
            _ => segments.push((s, e)),
        }
    }

    let kept: f64 = segments.iter().map(|(s, e)| e - s).sum();
    if kept < 1.0 || duration - kept < 0.3 {
        return None;
    }
    Some(segments.into_iter().map(|(s, e)| (round3(s), round3(e))).collect())
}

/// Time in the original clip → time in the tightened clip.
pub fn remap(t: f64, segments: &[Segment]) -> f64 {
    let mut out = 0.0;
    for (s, e) in segments {
        if t < *s {
            return out;
        }
        if t <= *e {
            return out + (t - s);
        }
        out += e - s;
    }
    out
}

fn shift(start: f64, end: f64, segments: Option<&[Segment]>, offset: f64) -> Option<(f64, f64)> {
    let (mut s, mut e) = (start - offset, end - offset);
    if let Some(segs) = segments {
        s = remap(s, segs);
        e = remap(e, segs);
    }
    (e - s >= 0.05).then_some((s, e))
}

/// Move absolute-time captions onto the output clip timeline; captions inside a cut pause vanish.
pub fn remap_captions(items: &[Caption], segments: Option<&[Segment]>, offset: f64) -> Vec<Caption> {
    items
        .iter()
        .filter_map(|c| {
            shift(c.start, c.end, segments, offset).map(|(start, end)| Caption { start, end, text: c.text.clone() })
        })
        .collect()
}

pub fn remap_words(items: &[Word], segments: Option<&[Segment]>, offset: f64) -> Vec<Word> {
    items
        .iter()
        .filter_map(|w| {
            shift(w.start, w.end, segments, offset).map(|(start, end)| Word { start, end, word: w.word.clone() })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn word(start: f64, end: f64) -> Word {
        Word { start, end, word: "x".into() }
    }

    #[test]
    fn cuts_long_pauses_between_words() {
        // Words at 10-12 and 15-17 (absolute); clip starts at 10, lasts 8s.
        let words = [word(10.0, 12.0), word(15.0, 17.0)];
        let segs = keep_segments(8.0, Some(&words), 10.0, None).unwrap();
        assert_eq!(segs, vec![(0.0, 2.12), (4.88, 7.12)]);
    }

    #[test]
    fn keeps_short_pauses() {
        let words = [word(0.0, 1.0), word(1.3, 2.0), word(2.2, 4.0)];
        assert_eq!(keep_segments(4.1, Some(&words), 0.0, None), None, "nothing worth cutting");
    }

    #[test]
    fn none_without_any_source() {
        assert_eq!(keep_segments(10.0, None, 0.0, None), None);
        assert_eq!(keep_segments(10.0, Some(&[]), 0.0, None), None);
    }

    #[test]
    fn remap_skips_removed_time() {
        let segs = [(0.0, 2.0), (5.0, 7.0)];
        assert_eq!(remap(1.0, &segs), 1.0);
        assert_eq!(remap(3.0, &segs), 2.0, "inside a cut collapses to the cut point");
        assert_eq!(remap(6.0, &segs), 3.0);
        assert_eq!(remap(9.0, &segs), 4.0);
    }

    #[test]
    fn remapped_captions_drop_the_ones_inside_cuts() {
        let caps = vec![
            Caption { start: 100.5, end: 101.5, text: "a".into() },
            Caption { start: 103.0, end: 104.0, text: "gone".into() },
            Caption { start: 105.5, end: 106.0, text: "b".into() },
        ];
        let segs = [(0.0, 2.0), (5.0, 7.0)];
        let out = remap_captions(&caps, Some(&segs), 100.0);
        let texts: Vec<&str> = out.iter().map(|c| c.text.as_str()).collect();
        assert_eq!(texts, vec!["a", "b"]);
        assert!((out[1].start - 2.5).abs() < 1e-9);
    }

    #[test]
    fn energy_detection_finds_speech_bursts() {
        let sr = 16_000u32;
        let mut audio = vec![0.0f32; sr as usize * 4];
        // Loud tone in 0.5-1.5s and 2.5-3.5s.
        for (i, s) in audio.iter_mut().enumerate() {
            let t = i as f64 / sr as f64;
            if (0.5..1.5).contains(&t) || (2.5..3.5).contains(&t) {
                *s = (t * 440.0 * std::f64::consts::TAU).sin() as f32 * 0.5;
            }
        }
        let spans = voiced_from_audio(&audio, sr);
        assert_eq!(spans.len(), 2, "{spans:?}");
        assert!((spans[0].0 - 0.5).abs() < 0.03 && (spans[1].1 - 3.5).abs() < 0.03, "{spans:?}");
        let segs = keep_segments(4.0, None, 0.0, Some((&audio, sr))).unwrap();
        assert_eq!(segs.len(), 2);
    }

    #[test]
    fn percentile_matches_numpy_linear() {
        assert_eq!(percentile(&[1.0, 2.0, 3.0, 4.0], 90.0), 3.7);
        assert_eq!(percentile(&[5.0], 90.0), 5.0);
    }
}
