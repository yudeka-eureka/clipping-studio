//! Local transcription with `whisper-cli` (whisper.cpp), port of `backend/app/transcribe.py`.
//!
//! - GGML models are downloaded once into `models/`, resumable, and checked against the SHA-256
//!   Hugging Face publishes for them.
//! - Word timestamps come from whisper.cpp's token offsets (`-ojf`): tokens are merged into words.
//! - `auto` language runs a quick detection pass first, so Malay (`ms`) can be corrected to
//!   Indonesian (`id`), the same fix the web backend applies.
//! - Results are cached per job (`source.words.json`, `clips/clip_<id>.words.json`).

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Mutex, OnceLock};

use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio_util::sync::CancellationToken;

use crate::error::{AppError, AppResult};
use crate::media::{ffmpeg, languages};
use crate::models::Word;
use crate::sys::process::{self, kill_tree, run_output, tail};

/// Extra audio on both sides so words at the clip edges are not cut.
pub const PAD: f64 = 0.6;
const MODEL_BASE_URL: &str = "https://huggingface.co/ggerganov/whisper.cpp/resolve/main";

pub struct ModelInfo {
    pub name: &'static str,
    pub size: u64,
    /// SHA-256 published by Hugging Face (`X-Linked-Etag`) for `ggml-<name>.bin`.
    pub sha256: &'static str,
}

pub const MODELS: &[ModelInfo] = &[
    ModelInfo {
        name: "small",
        size: 487_601_967,
        sha256: "1be3a9b2063867b937e64e2ec7483364a79917e157fa98c5d94b5c1fffea987b",
    },
    ModelInfo {
        name: "medium",
        size: 1_533_763_059,
        sha256: "6c14d5adee5f86394037b4e4e8b59f1673b6cee10e3cf0b11bbdbee79c156208",
    },
    ModelInfo {
        name: "large-v3-turbo",
        size: 1_624_555_275,
        sha256: "1fc70f774d38eb169993ac391eea357ef47c88757ef72ee5943879b7e8e2bc69",
    },
];

pub fn model_info(name: &str) -> Option<&'static ModelInfo> {
    MODELS.iter().find(|m| m.name == name)
}

pub fn model_path(models_dir: &Path, name: &str) -> PathBuf {
    models_dir.join(format!("ggml-{name}.bin"))
}

/// Downloaded and complete (size check only; the hash was verified when it was downloaded).
pub fn model_ready(models_dir: &Path, name: &str) -> bool {
    let path = model_path(models_dir, name);
    match (model_info(name), path.metadata()) {
        (Some(info), Ok(meta)) => meta.len() == info.size,
        // A model we do not know (placed by hand): accept any non-empty file.
        (None, Ok(meta)) => meta.len() > 0,
        _ => false,
    }
}

fn download_lock(name: &str) -> std::sync::Arc<tokio::sync::Mutex<()>> {
    static LOCKS: OnceLock<Mutex<std::collections::HashMap<String, std::sync::Arc<tokio::sync::Mutex<()>>>>> =
        OnceLock::new();
    let map = LOCKS.get_or_init(Default::default);
    let mut map = map.lock().unwrap_or_else(|p| p.into_inner());
    map.entry(name.to_string()).or_default().clone()
}

/// Download `ggml-<name>.bin` if needed. `on_progress(done, total)` is called as bytes arrive.
pub async fn ensure_model(
    http: &reqwest::Client,
    models_dir: &Path,
    name: &str,
    on_progress: &(dyn Fn(u64, u64) + Send + Sync),
    cancel: &CancellationToken,
) -> AppResult<PathBuf> {
    let info = model_info(name).ok_or_else(|| AppError::Invalid(format!("Model Whisper tidak dikenal: {name}")))?;
    let path = model_path(models_dir, name);
    let lock = download_lock(name);
    let _guard = lock.lock().await;
    if model_ready(models_dir, name) {
        return Ok(path);
    }
    std::fs::create_dir_all(models_dir)?;
    let part = path.with_extension("bin.part");
    let mut hasher = Sha256::new();
    let mut have = 0u64;
    if let Ok(existing) = std::fs::read(&part) {
        if (existing.len() as u64) < info.size {
            hasher.update(&existing);
            have = existing.len() as u64;
        }
    }
    if have == 0 {
        let _ = std::fs::remove_file(&part);
    }
    let url = format!("{MODEL_BASE_URL}/ggml-{name}.bin");
    let mut req = http.get(&url);
    if have > 0 {
        req = req.header(reqwest::header::RANGE, format!("bytes={have}-"));
    }
    let resp = req.send().await?;
    let status = resp.status();
    if status == reqwest::StatusCode::OK && have > 0 {
        // The server ignored the range: start over.
        hasher = Sha256::new();
        have = 0;
    } else if !status.is_success() {
        return Err(AppError::msg(format!("Gagal mengunduh model Whisper ({status}).")));
    }
    let mut file = tokio::fs::OpenOptions::new()
        .create(true)
        .write(true)
        .append(have > 0)
        .truncate(have == 0)
        .open(&part)
        .await?;
    let mut stream = resp.bytes_stream();
    on_progress(have, info.size);
    loop {
        let chunk = tokio::select! {
            chunk = stream.next() => chunk,
            _ = cancel.cancelled() => {
                file.flush().await?;
                return Err(AppError::Cancelled);
            }
        };
        let Some(chunk) = chunk else { break };
        let chunk = chunk?;
        hasher.update(&chunk);
        file.write_all(&chunk).await?;
        have += chunk.len() as u64;
        on_progress(have.min(info.size), info.size);
    }
    file.flush().await?;
    drop(file);
    let digest = hex::encode(hasher.finalize());
    if have != info.size || digest != info.sha256 {
        let _ = std::fs::remove_file(&part);
        return Err(AppError::msg(
            "Model Whisper yang diunduh rusak atau tidak lengkap. Coba lagi; unduhan akan dimulai dari awal.",
        ));
    }
    std::fs::rename(&part, &path)?;
    Ok(path)
}

// ---------- whisper-cli output ----------

/// Bracketed non-speech markers such as `[BLANK_AUDIO]`, `[Musik]`, `(tertawa)`.
fn is_marker(word: &str) -> bool {
    let w = word.trim();
    (w.starts_with('[') && w.ends_with(']')) || (w.starts_with('(') && w.ends_with(')')) || (w.starts_with('*') && w.ends_with('*') && w.len() > 1)
}

/// Merge whisper.cpp tokens (`-ojf`) into words with absolute times (`offset` + token ms).
/// A token starting with a space begins a new word; other tokens continue the previous one,
/// except in scripts written without spaces (Japanese, Chinese, Thai…), where each token is its
/// own word: otherwise a whole Japanese sentence would become one 8-second "word".
/// Punctuation never stretches a word's timing, and words without letters or digits are dropped.
pub fn words_from_json(json: &Value, offset: f64) -> Vec<Word> {
    words_and_segments(json, offset).0
}

/// Words, plus the index of each whisper segment's first word. Segments are how whisper itself
/// split the speech (a sentence, a sung line), which punctuation alone does not show for lyrics
/// or for scripts without spaces. (Indices, not times: whisper often gives several words of a
/// segment the same start time.)
pub fn words_and_segments(json: &Value, offset: f64) -> (Vec<Word>, Vec<usize>) {
    struct Acc {
        word: Word,
        wordy: bool,
    }
    let mut done: Vec<Acc> = Vec::new();
    let mut current: Option<Acc> = None;
    // Index into `done` where each segment's words begin.
    let mut seg_first: Vec<usize> = Vec::new();
    for seg in json["transcription"].as_array().into_iter().flatten() {
        seg_first.push(done.len());
        for tok in seg["tokens"].as_array().into_iter().flatten() {
            let text = tok["text"].as_str().unwrap_or_default();
            if text.trim().is_empty() || text.starts_with("[_") {
                continue;
            }
            let from = tok["offsets"]["from"].as_f64().unwrap_or(0.0) / 1000.0 + offset;
            let to = (tok["offsets"]["to"].as_f64().unwrap_or(0.0) / 1000.0 + offset).max(from);
            let wordy = text.chars().any(char::is_alphanumeric);
            let spaceless_break = |acc: &Acc| {
                wordy
                    && acc.wordy
                    && (text.chars().next().is_some_and(languages::is_spaceless)
                        || acc.word.word.chars().last().is_some_and(languages::is_spaceless))
            };
            match current.as_mut() {
                Some(acc) if !text.starts_with(' ') && !spaceless_break(acc) => {
                    acc.word.word.push_str(text);
                    if wordy {
                        if !acc.wordy {
                            acc.word.start = from;
                        }
                        acc.word.end = acc.word.end.max(to);
                        acc.wordy = true;
                    }
                }
                _ => {
                    done.extend(current.take());
                    current = Some(Acc { word: Word { start: from, end: to, word: text.trim().to_string() }, wordy });
                }
            }
        }
        // A new segment always starts a new word.
        done.extend(current.take());
    }
    let mut words = Vec::new();
    let mut starts = Vec::new();
    let mut boundaries = seg_first.into_iter().peekable();
    // Set at a segment boundary until the segment's first kept word (markers are dropped).
    let mut new_segment = false;
    for (i, a) in done.into_iter().enumerate() {
        while boundaries.next_if(|&b| b <= i).is_some() {
            new_segment = true;
        }
        if !a.wordy || is_marker(&a.word.word) {
            continue;
        }
        let word = Word { start: round3(a.word.start), end: round3(a.word.end), word: a.word.word };
        if std::mem::take(&mut new_segment) {
            starts.push(words.len());
        }
        words.push(word);
    }
    (words, starts)
}

fn round3(x: f64) -> f64 {
    (x * 1000.0).round() / 1000.0
}

/// Language from `auto-detected language: xx (p = ...)`; whisper often confuses Indonesian with Malay.
pub fn detected_language(stderr: &str) -> Option<String> {
    let rest = stderr.split("auto-detected language:").nth(1)?;
    let code: String = rest.trim_start().chars().take_while(|c| c.is_ascii_alphabetic()).collect();
    match code.as_str() {
        "" => None,
        "ms" => Some("id".into()),
        _ => Some(code),
    }
}

pub fn progress_percent(line: &str) -> Option<f64> {
    let rest = line.split("progress =").nth(1)?;
    let pct: f64 = rest.trim().trim_end_matches('%').trim().parse().ok()?;
    Some((pct / 100.0).clamp(0.0, 1.0))
}

/// Words whose middle falls inside `[start, end]`.
pub fn words_in(words: &[Word], start: f64, end: f64) -> Vec<Word> {
    words
        .iter()
        .filter(|w| {
            let mid = (w.start + w.end) / 2.0;
            mid >= start && mid <= end
        })
        .cloned()
        .collect()
}

// ---------- running whisper-cli ----------

/// Words plus the language whisper heard: the configured one, or what auto-detection found
/// (`None` when detection gave nothing usable).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Transcript {
    pub words: Vec<Word>,
    pub language: Option<String>,
    /// Index in `words` of each whisper segment's first word (empty in older caches).
    pub segments: Vec<usize>,
}

impl Transcript {
    /// The words whose middle falls inside `[start, end]` (like [`words_in`]), keeping the
    /// segment starts among them.
    pub fn slice(&self, start: f64, end: f64) -> Transcript {
        let mut first = self.segments.iter().copied().collect::<std::collections::HashSet<_>>();
        let mut out = Transcript { language: self.language.clone(), ..Transcript::default() };
        for (i, w) in self.words.iter().enumerate() {
            let mid = (w.start + w.end) / 2.0;
            if mid < start || mid > end {
                continue;
            }
            if first.remove(&i) {
                out.segments.push(out.words.len());
            }
            out.words.push(w.clone());
        }
        out
    }
}

#[derive(Debug, Clone)]
pub struct Whisper {
    pub cli: PathBuf,
    pub ffmpeg: PathBuf,
    pub model: PathBuf,
    pub model_name: String,
    /// `auto` or a whisper language code.
    pub language: String,
    /// Translate the speech into English (`--translate`) instead of transcribing it.
    pub translate: bool,
}

fn threads() -> String {
    std::thread::available_parallelism().map(|n| n.get().min(8)).unwrap_or(4).to_string()
}

impl Whisper {
    async fn detect_language(&self, wav: &Path, cancel: &CancellationToken) -> Option<String> {
        let mut cmd = process::command(&self.cli);
        cmd.arg("-m").arg(&self.model).arg("-f").arg(wav).args(["-l", "auto", "-dl", "-t", &threads()]);
        let out = run_output(&mut cmd, std::time::Duration::from_secs(300), Some(cancel)).await.ok()?;
        detected_language(&String::from_utf8_lossy(&out.stderr))
    }

    /// Words with absolute timestamps (seconds from the start of `src`) for `span` = `(start, end)`.
    /// With `translate`, the words are English and `language` is still the spoken one.
    pub async fn transcribe(
        &self,
        src: &Path,
        (start, end): (f64, f64),
        hint: &str,
        work_dir: &Path,
        on_progress: &(dyn Fn(f64) + Send + Sync),
        cancel: &CancellationToken,
    ) -> AppResult<Transcript> {
        let a0 = (start - PAD).max(0.0);
        let a1 = end + PAD;
        if a1 - a0 < 0.3 {
            return Ok(Transcript::default());
        }
        let tmp_dir = work_dir.join(".whisper");
        std::fs::create_dir_all(&tmp_dir)?;
        let base = tmp_dir.join(crate::models::short_id());
        let wav = base.with_extension("wav");
        let json_path = base.with_extension("json");
        let result = async {
            ffmpeg::extract_wav(&self.ffmpeg, src, a0, a1, &wav, cancel).await?;
            let language = if self.language == "auto" {
                self.detect_language(&wav, cancel).await.unwrap_or_else(|| "auto".into())
            } else {
                self.language.clone()
            };
            let mut cmd = process::command(&self.cli);
            cmd.arg("-m").arg(&self.model).arg("-f").arg(&wav).arg("-of").arg(&base);
            cmd.args(["-l", &language, "-ojf", "-pp", "-t", &threads(), "-sns"]);
            if self.translate {
                cmd.arg("-tr");
            }
            // The hint is in the spoken language; as a prompt it would pull a translation back
            // into that language.
            let hint: String = if self.translate { String::new() } else { hint.chars().take(400).collect() };
            if hint.trim().is_empty() {
                // Like `condition_on_previous_text=False`: no repetition loops on long audio.
                cmd.args(["-mc", "0"]);
            } else {
                cmd.arg("--prompt").arg(hint.trim());
            }
            cmd.stdout(Stdio::null()).stderr(Stdio::piped());
            let mut child = cmd.spawn().map_err(|e| AppError::msg(format!("whisper-cli tidak bisa dijalankan: {e}")))?;
            let pid = child.id();
            let stderr = child.stderr.take();
            let mut log = Vec::new();
            let work = async {
                if let Some(err) = stderr {
                    let mut lines = BufReader::new(err).lines();
                    while let Ok(Some(line)) = lines.next_line().await {
                        if let Some(p) = progress_percent(&line) {
                            on_progress(p.min(0.99));
                        } else {
                            log.push(line);
                            if log.len() > 200 {
                                log.drain(..100);
                            }
                        }
                    }
                }
                child.wait().await
            };
            let status = tokio::select! {
                status = work => status?,
                _ = cancel.cancelled() => {
                    kill_tree(pid);
                    return Err(AppError::Cancelled);
                }
            };
            if !status.success() {
                return Err(AppError::msg(format!("Whisper gagal: {}", tail(&log.join("\n"), 3))));
            }
            let json: Value = serde_json::from_slice(&std::fs::read(&json_path)?)?;
            on_progress(1.0);
            let heard = if language == "auto" { detected_language(&log.join("\n")) } else { Some(language) };
            let (words, segments) = words_and_segments(&json, a0);
            Ok(Transcript { words, segments, language: heard }.slice(start, end))
        }
        .await;
        let _ = std::fs::remove_file(&wav);
        let _ = std::fs::remove_file(&json_path);
        let _ = std::fs::remove_file(base.with_extension("part.wav"));
        result
    }
}

// ---------- cache (same file shape as the web backend) ----------

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CacheKey {
    pub start: f64,
    pub end: f64,
    pub model: String,
    pub lang: String,
}

impl CacheKey {
    pub fn new(start: f64, end: f64, model: &str, lang: &str) -> CacheKey {
        let r2 = |x: f64| (x * 100.0).round() / 100.0;
        CacheKey { start: r2(start), end: r2(end), model: model.into(), lang: lang.into() }
    }
}

#[derive(Debug, Serialize, Deserialize)]
struct CacheFile {
    key: CacheKey,
    words: Vec<Word>,
    /// Added for desktop subtitle translation; older files (and the web backend's) lack it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    language: Option<String>,
    /// Added for the project transcript view; older files lack it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    segments: Vec<usize>,
}

pub fn read_cache(path: &Path) -> Option<(CacheKey, Transcript)> {
    let data: CacheFile = serde_json::from_slice(&std::fs::read(path).ok()?).ok()?;
    Some((data.key, Transcript { words: data.words, language: data.language, segments: data.segments }))
}

pub fn write_cache(path: &Path, key: &CacheKey, transcript: &Transcript) -> AppResult<()> {
    let body = serde_json::to_vec(&CacheFile {
        key: key.clone(),
        words: transcript.words.clone(),
        language: transcript.language.clone(),
        segments: transcript.segments.clone(),
    })?;
    let tmp = path.with_extension("json.part");
    std::fs::write(&tmp, body)?;
    std::fs::rename(tmp, path)?;
    Ok(())
}

/// Cached words for `[start, end]`: an exact cache hit, or a slice of the whole-video transcript
/// made with the same model and language.
pub fn cached_words(exact: &Path, source: &Path, key: &CacheKey) -> Option<Transcript> {
    if let Some((k, t)) = read_cache(exact) {
        if &k == key {
            return Some(t);
        }
    }
    let (k, t) = read_cache(source)?;
    (k.model == key.model && k.lang == key.lang && k.start <= key.start + 0.01 && k.end + 0.01 >= key.end)
        .then(|| t.slice(key.start, key.end))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn tok(text: &str, from: u64, to: u64) -> Value {
        json!({ "text": text, "offsets": { "from": from, "to": to } })
    }

    #[test]
    fn merges_tokens_into_words() {
        let json = json!({ "transcription": [
            { "tokens": [tok("[_BEG_]", 0, 0), tok(" And", 320, 370), tok(" so", 370, 530), tok(",", 690, 860),
                         tok(" Indo", 900, 1000), tok("nesia", 1000, 1300), tok("!", 1300, 1500), tok("[_TT_150]", 1500, 1500)] },
            { "tokens": [tok("Kita", 2000, 2300), tok(" [", 2400, 2500), tok("BL", 2500, 2500), tok("ANK", 2500, 2500),
                         tok("_AUDIO", 2500, 2600), tok("]", 2600, 3000)] }
        ]});
        let words = words_from_json(&json, 10.0);
        let got: Vec<(&str, f64, f64)> = words.iter().map(|w| (w.word.as_str(), w.start, w.end)).collect();
        assert_eq!(
            got,
            vec![("And", 10.32, 10.37), ("so,", 10.37, 10.53), ("Indonesia!", 10.9, 11.3), ("Kita", 12.0, 12.3)]
        );
    }

    #[test]
    fn keeps_where_whisper_started_each_segment() {
        let json = json!({ "transcription": [
            { "tokens": [tok("[_BEG_]", 0, 0), tok(" And", 320, 370), tok(" so.", 370, 530)] },
            // Nothing but markers: no words, so no segment start either.
            { "tokens": [tok("[_BEG_]", 600, 600), tok("[_TT_50]", 650, 650)] },
            // A music note is not a word; the segment starts at the first real one.
            { "tokens": [tok(" ♪", 1900, 2000), tok(" Kita", 2000, 2300), tok(" lagi", 2300, 2500)] }
        ]});
        let (words, segments) = words_and_segments(&json, 10.0);
        assert_eq!(words.len(), 4);
        assert_eq!(segments, [0, 2]);
        assert_eq!((words[0].word.as_str(), words[2].word.as_str()), ("And", "Kita"));
        let t = Transcript { words, segments, language: None };
        let part = t.slice(11.9, 13.0);
        assert_eq!((part.words.len(), part.segments), (2, vec![0]));
        assert!(t.slice(12.2, 13.0).segments.is_empty(), "Kita is outside, so its segment start is too");
        assert_eq!(t.slice(20.0, 30.0), Transcript::default());
    }

    #[test]
    fn japanese_tokens_are_separate_words() {
        // Real `-ojf` tokens for 恥じはように名前を呼ぶ (small model, a Japanese song at 0:45).
        let toks = ["[_BEG_]", "恥", "じ", "は", "ように", "名", "前", "を", "呼", "ぶ", "。", "[_TT_410]"];
        let json = json!({ "transcription": [{ "tokens": toks.iter().enumerate()
            .map(|(i, t)| tok(t, i as u64 * 100, i as u64 * 100 + 100)).collect::<Vec<_>>() }] });
        let words = words_from_json(&json, 0.0);
        let got: Vec<&str> = words.iter().map(|w| w.word.as_str()).collect();
        assert_eq!(got, ["恥", "じ", "は", "ように", "名", "前", "を", "呼", "ぶ。"]);
        // Each keeps its own timing instead of one word spanning the sentence.
        assert_eq!((words[3].start, words[3].end), (0.4, 0.5));
        // Opening brackets stay with the word they open; Latin words inside still merge.
        let json = json!({ "transcription": [{ "tokens": [tok("「", 0, 10), tok("みん", 10, 20), tok(" You", 20, 30), tok("Tube", 30, 40)] }] });
        let got: Vec<String> = words_from_json(&json, 0.0).into_iter().map(|w| w.word).collect();
        assert_eq!(got, ["「みん", "YouTube"]);
    }

    #[test]
    fn detects_language_and_progress() {
        assert_eq!(detected_language("x\nwhisper_full_with_state: auto-detected language: ms (p = 0.61)\n"), Some("id".into()));
        assert_eq!(detected_language("auto-detected language: en (p = 0.95)"), Some("en".into()));
        assert_eq!(detected_language("nothing"), None);
        assert_eq!(progress_percent("whisper_print_progress_callback: progress =  45%"), Some(0.45));
        assert_eq!(progress_percent("main: processing"), None);
    }

    #[test]
    fn cache_reuses_the_source_transcript() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("source.words.json");
        let clip = dir.path().join("clip_a.words.json");
        let w = |s: f64, e: f64, t: &str| Word { start: s, end: e, word: t.into() };
        let words = vec![w(1.0, 1.4, "satu"), w(5.0, 5.4, "dua"), w(9.0, 9.6, "tiga")];
        let t = |words: &[Word]| Transcript { words: words.to_vec(), language: Some("id".into()), segments: Vec::new() };
        write_cache(&source, &CacheKey::new(0.0, 60.0, "small", "auto"), &t(&words)).unwrap();
        let key = CacheKey::new(4.0, 10.0, "small", "auto");
        let sliced = cached_words(&clip, &source, &key).unwrap();
        assert_eq!((sliced.words.len(), sliced.language.as_deref()), (2, Some("id")));
        // Different model: no reuse.
        assert!(cached_words(&clip, &source, &CacheKey::new(4.0, 10.0, "medium", "auto")).is_none());
        write_cache(&clip, &key, &t(&words[..1])).unwrap();
        assert_eq!(cached_words(&clip, &source, &key).unwrap().words, vec![w(1.0, 1.4, "satu")]);
        // Files written before the language field (and by the web backend) still load.
        std::fs::write(&clip, serde_json::to_vec(&json!({ "key": key, "words": [w(1.0, 1.4, "satu")] })).unwrap()).unwrap();
        assert_eq!(cached_words(&clip, &source, &key).unwrap().language, None);
    }

    #[test]
    fn knows_every_selectable_model() {
        for (name, _) in crate::storage::settings::WHISPER_MODELS {
            let info = model_info(name).unwrap_or_else(|| panic!("no download info for {name}"));
            assert_eq!(info.sha256.len(), 64);
        }
        let dir = tempfile::tempdir().unwrap();
        assert!(!model_ready(dir.path(), "small"));
        std::fs::write(model_path(dir.path(), "small"), b"short").unwrap();
        assert!(!model_ready(dir.path(), "small"));
    }

    /// `CLIPPING_WHISPER_CLI=... CLIPPING_WHISPER_MODEL=... cargo test live_whisper -- --ignored --nocapture`
    #[tokio::test]
    #[ignore]
    async fn live_whisper() {
        let cli = std::env::var("CLIPPING_WHISPER_CLI").expect("CLIPPING_WHISPER_CLI");
        let model = std::env::var("CLIPPING_WHISPER_MODEL").expect("CLIPPING_WHISPER_MODEL");
        let audio = std::env::var("CLIPPING_WHISPER_AUDIO").expect("CLIPPING_WHISPER_AUDIO");
        let dir = tempfile::tempdir().unwrap();
        let w = Whisper {
            cli: cli.into(),
            ffmpeg: which::which("ffmpeg").unwrap(),
            model: model.into(),
            model_name: "base".into(),
            language: std::env::var("CLIPPING_WHISPER_LANGUAGE").unwrap_or_else(|_| "auto".into()),
            translate: std::env::var_os("CLIPPING_WHISPER_TRANSLATE").is_some(),
        };
        let Transcript { words, language, .. } = w
            .transcribe(Path::new(&audio), (2.0, 9.0), "", dir.path(), &|p| eprintln!("progress {p:.2}"), &CancellationToken::new())
            .await
            .unwrap();
        eprintln!("language: {language:?}");
        eprintln!("{words:#?}");
        assert!(words.len() > 5);
        assert!(words.iter().all(|w| w.start >= 1.0 && w.end <= 10.0));
        assert!(!dir.path().join(".whisper").read_dir().unwrap().any(|_| true), "temp files cleaned up");
    }
}
