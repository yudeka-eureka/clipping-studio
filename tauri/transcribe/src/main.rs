//! `clipping-transcribe`: Clipping Studio's command-line transcriber.
//!
//! Runs whisper.cpp's whisper-cli on an audio or video file and shows each segment as soon as it
//! is decoded. Esc, Ctrl+C or SIGTERM pause whisper and ask before stopping; on "yes" the finished
//! segments are written to the output file first, then the program exits.

#[path = "../../src-tauri/src/media/languages.rs"]
#[allow(dead_code)]
mod languages;
mod locate;
mod segments;
mod term;

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::process::{ExitStatus, Stdio};
use std::time::{Duration, Instant};

use anyhow::{anyhow, bail, Context, Result};
use clap::Parser;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::{Child, Command};
use tokio::sync::mpsc;

use segments::{Format, Meta, Segment};
use term::{Event, Key, Reason, Term};

#[derive(Parser, Debug)]
#[command(
    name = "clipping-transcribe",
    version,
    about = "Transcribe audio or video with whisper.cpp (the engine Clipping Studio uses).",
    after_help = "Stopping: Esc or Ctrl+C (and SIGTERM) pause whisper and ask \"stop?\". On yes, the finished \
                  segments are saved to --output first. Without a terminal to ask (scripts, services) or when the \
                  terminal closes, it saves and stops right away.\n\
                  Exit codes: 0 done, 1 error, 130 stopped (Ctrl+C/Esc), 143 stopped (SIGTERM), 129 terminal closed."
)]
struct Args {
    /// Audio or video file (anything ffmpeg reads; .wav/.mp3/.flac/.ogg also work without ffmpeg).
    input: Option<PathBuf>,
    /// Spoken language: `auto` or a whisper code such as id, en, ja (see --list-languages).
    #[arg(short, long, default_value = "auto")]
    language: String,
    /// Translate the speech into English instead of transcribing it.
    #[arg(long)]
    translate: bool,
    /// Model name from Clipping Studio's model folder (small, medium, large-v3-turbo…) or a path to a ggml .bin file.
    #[arg(short, long, default_value = "small")]
    model: String,
    /// Write the transcript here; the format follows the extension (.txt, .srt, .vtt, .json).
    #[arg(short, long)]
    output: Option<PathBuf>,
    /// Output format, when the extension does not say.
    #[arg(long, value_enum)]
    format: Option<Format>,
    /// CPU threads for whisper (default: up to 8).
    #[arg(short, long)]
    threads: Option<usize>,
    /// whisper-cli to run (default: the one installed with Clipping Studio, then PATH).
    #[arg(long)]
    whisper: Option<PathBuf>,
    /// ffmpeg to convert the input with (default: PATH).
    #[arg(long)]
    ffmpeg: Option<PathBuf>,
    /// List the language codes and exit.
    #[arg(long)]
    list_languages: bool,
}

#[tokio::main(flavor = "current_thread")]
async fn main() {
    let args = Args::parse();
    let code = match run(args).await {
        Ok(code) => code,
        Err(err) => {
            eprintln!("clipping-transcribe: {err:#}");
            1
        }
    };
    std::process::exit(code);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stage {
    Convert,
    Detect,
    Transcribe,
}

enum Outcome {
    Exited(ExitStatus),
    Stopped(Reason),
}

enum Step {
    Out(Option<Vec<u8>>),
    Err(Option<Vec<u8>>),
    Event(Option<Event>),
    Exit(ExitStatus),
    Tick,
}

struct Session {
    term: Term,
    events: mpsc::UnboundedReceiver<Event>,
    segments: Vec<Segment>,
    language: Option<String>,
    progress: f64,
    /// Length of the converted audio, for progress between whisper's own 5% steps.
    audio_secs: Option<f64>,
    started: Instant,
    output: Option<PathBuf>,
    /// Last lines whisper / ffmpeg wrote to stderr, for error messages.
    tail: VecDeque<String>,
}

fn default_threads() -> usize {
    std::thread::available_parallelism().map(|n| n.get().min(8)).unwrap_or(4)
}

fn language_label(code: &str) -> String {
    languages::name(code).map(|n| format!("{n} ({code})")).unwrap_or_else(|| code.to_string())
}

/// Child processes get their own process group (Unix) / console group (Windows): Ctrl+C in the
/// terminal must reach only this program, which then decides whether whisper stops.
fn command(program: &Path) -> Command {
    let mut cmd = Command::new(program);
    cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).kill_on_drop(true);
    #[cfg(unix)]
    cmd.process_group(0);
    // If this program is killed outright (SIGKILL), whisper must not keep running on its own.
    #[cfg(target_os = "linux")]
    // SAFETY: prctl is async-signal-safe and touches only the child being started.
    unsafe {
        cmd.pre_exec(|| {
            libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL);
            Ok(())
        });
    }
    #[cfg(windows)]
    cmd.creation_flags(0x0000_0200); // CREATE_NEW_PROCESS_GROUP
    cmd
}

/// Signal the child's whole process group (it leads its own, see `command`), so a whisper that
/// is a wrapper script is stopped together with what it started.
#[cfg(unix)]
fn signal_group(child: &Child, sig: libc::c_int) -> bool {
    match child.id() {
        // SAFETY: kill(2) on the process group of our own child.
        Some(pid) => unsafe { libc::kill(-(pid as libc::pid_t), sig) == 0 },
        None => false,
    }
}

/// SIGSTOP while the question is on screen, so whisper does not keep burning the CPU.
#[cfg(unix)]
fn pause(child: &Child, on: bool) -> bool {
    signal_group(child, if on { libc::SIGSTOP } else { libc::SIGCONT })
}

#[cfg(not(unix))]
fn pause(_child: &Child, _on: bool) -> bool {
    false
}

fn kill(child: &mut Child) {
    #[cfg(unix)]
    signal_group(child, libc::SIGKILL);
    let _ = child.start_kill();
}

impl Session {
    fn question(&self, stage: Stage, reason: Reason, paused: bool) -> String {
        let mut q = String::from("\n");
        q.push_str(reason.describe());
        if paused {
            q.push_str("Paused. ");
        }
        let n = self.segments.len();
        let what = match (stage, n, &self.output) {
            (Stage::Transcribe, 1.., Some(out)) => format!(
                "Stop and save? {n} finished segment{} (up to {}) will be written to {}.",
                if n == 1 { "" } else { "s" },
                segments::short_clock(self.segments[n - 1].end),
                out.display()
            ),
            (Stage::Transcribe, 1, None) => "Stop now? The 1 finished segment is printed above.".to_string(),
            (Stage::Transcribe, _, None) if n > 1 => format!("Stop now? The {n} finished segments are printed above."),
            _ => "Stop now? Nothing has been transcribed yet.".to_string(),
        };
        q.push_str(&what);
        q.push_str(" [y/N] ");
        q
    }

    /// `Some(reason)` to stop. With a person at the terminal it asks first; a second Ctrl+C or
    /// SIGTERM while asking means yes.
    async fn should_stop(&mut self, ev: Event, child: &Child, stage: Stage) -> Option<Reason> {
        let reason = ev.stop_reason()?;
        if reason == Reason::Hangup || !self.term.interactive {
            return Some(reason);
        }
        let paused = pause(child, true);
        let question = self.question(stage, reason, paused);
        self.term.ask(&question);
        let decision = loop {
            match self.events.recv().await {
                Some(Event::Key(Key::Yes)) => break Some(reason),
                Some(Event::Key(Key::No | Key::Enter | Key::Esc)) => break None,
                Some(Event::Key(Key::CtrlC)) => break Some(Reason::User),
                Some(Event::Interrupt) => break Some(Reason::Interrupt),
                Some(Event::Terminate) => break Some(Reason::Terminate),
                Some(Event::Hangup) | None => break Some(Reason::Hangup),
                Some(Event::Key(Key::Other)) => continue,
            }
        };
        match decision {
            Some(_) => self.term.answer("yes, stopping."),
            None => {
                self.term.answer("no, continuing.");
                if paused {
                    pause(child, false);
                }
            }
        }
        decision
    }

    fn status(&mut self, stage: Stage) {
        let elapsed = segments::short_clock(self.started.elapsed().as_secs_f64());
        let text = match stage {
            Stage::Convert => format!("Converting audio… {elapsed} · Esc or Ctrl+C to stop"),
            Stage::Detect => format!("Detecting the language… {elapsed} · Esc or Ctrl+C to stop"),
            Stage::Transcribe => {
                // whisper reports progress in 5% steps; finished segments tell more on long files.
                let heard = match (self.audio_secs, self.segments.last()) {
                    (Some(total), Some(last)) if total > 0.0 => (last.end / total).min(1.0),
                    _ => 0.0,
                };
                let n = self.segments.len();
                format!(
                    "{:3.0}% · {n} segment{} · {elapsed} · Esc or Ctrl+C to stop",
                    self.progress.max(heard) * 100.0,
                    if n == 1 { "" } else { "s" }
                )
            }
        };
        self.term.set_status(Some(text));
    }

    fn on_stdout(&mut self, stage: Stage, line: &str) {
        if stage != Stage::Transcribe {
            return;
        }
        if let Some(seg) = segments::parse_line(line) {
            // A terminal gets timestamps; a pipe or file gets the plain transcript.
            let shown = if self.term.stdout_is_terminal() {
                format!("[{} → {}] {}", segments::short_clock(seg.start), segments::short_clock(seg.end), seg.text)
            } else {
                seg.text.clone()
            };
            self.segments.push(seg);
            self.term.line(&shown);
            self.status(stage);
        }
    }

    fn on_stderr(&mut self, stage: Stage, line: &str) {
        if let Some(p) = segments::progress(line) {
            self.progress = p;
            self.status(stage);
        } else if let Some((code, p)) = segments::detected_language(line) {
            // Never round 99.96% up to a claim of certainty.
            let sure = p.map(|p| format!(", {:.1}% sure", (p * 100.0).min(99.9))).unwrap_or_default();
            self.term.note(&format!("Language: {}{sure}", language_label(&code)));
            self.language = Some(code);
        } else if !line.trim().is_empty() {
            self.tail.push_back(line.trim().to_string());
            if self.tail.len() > 20 {
                self.tail.pop_front();
            }
        }
    }

    fn tail(&self, n: usize) -> String {
        let skip = self.tail.len().saturating_sub(n);
        self.tail.iter().skip(skip).cloned().collect::<Vec<_>>().join(" | ")
    }

    async fn supervise(&mut self, mut cmd: Command, stage: Stage) -> Result<Outcome> {
        self.tail.clear();
        self.started = Instant::now();
        self.status(stage);
        let mut tick = tokio::time::interval(Duration::from_secs(1));
        let program = cmd.as_std().get_program().to_string_lossy().into_owned();
        let mut child = cmd.spawn().with_context(|| format!("could not start {program}"))?;
        let mut out = BufReader::new(child.stdout.take().ok_or_else(|| anyhow!("no stdout"))?).split(b'\n');
        let mut err = BufReader::new(child.stderr.take().ok_or_else(|| anyhow!("no stderr"))?).split(b'\n');
        let (mut out_open, mut err_open) = (true, true);
        loop {
            let step = tokio::select! {
                r = out.next_segment(), if out_open => Step::Out(r?),
                r = err.next_segment(), if err_open => Step::Err(r?),
                ev = self.events.recv() => Step::Event(ev),
                st = child.wait(), if !out_open && !err_open => Step::Exit(st?),
                _ = tick.tick() => Step::Tick,
            };
            match step {
                Step::Out(Some(bytes)) => self.on_stdout(stage, String::from_utf8_lossy(&bytes).trim_end()),
                Step::Out(None) => out_open = false,
                Step::Err(Some(bytes)) => self.on_stderr(stage, String::from_utf8_lossy(&bytes).trim_end()),
                Step::Err(None) => err_open = false,
                Step::Exit(status) => {
                    self.term.set_status(None);
                    return Ok(Outcome::Exited(status));
                }
                Step::Event(None) => {}
                Step::Tick => self.status(stage),
                Step::Event(Some(ev)) => {
                    if let Some(reason) = self.should_stop(ev, &child, stage).await {
                        kill(&mut child);
                        // Keep segments whisper printed before it was killed.
                        while out_open {
                            match tokio::time::timeout(Duration::from_secs(2), out.next_segment()).await {
                                Ok(Ok(Some(bytes))) => self.on_stdout(stage, String::from_utf8_lossy(&bytes).trim_end()),
                                _ => out_open = false,
                            }
                        }
                        let _ = tokio::time::timeout(Duration::from_secs(5), child.wait()).await;
                        self.term.set_status(None);
                        return Ok(Outcome::Stopped(reason));
                    }
                    self.status(stage);
                }
            }
        }
    }

    fn save(&mut self, format: Format, translated: bool, complete: bool) -> Result<()> {
        let Some(out) = self.output.clone() else { return Ok(()) };
        if self.segments.is_empty() && !complete {
            self.term.note("Nothing was transcribed yet, so no file was written.");
            return Ok(());
        }
        let meta = Meta { language: self.language.as_deref(), translated, complete };
        segments::write(&out, &segments::render(format, &self.segments, &meta))
            .with_context(|| format!("could not write {}", out.display()))?;
        let n = self.segments.len();
        let upto = self.segments.last().map(|s| format!(" (up to {})", segments::short_clock(s.end))).unwrap_or_default();
        let verb = if complete { "Saved" } else { "Saved the finished part:" };
        self.term.note(&format!("{verb} {n} segment{}{upto} → {}", if n == 1 { "" } else { "s" }, out.display()));
        Ok(())
    }
}

async fn run(args: Args) -> Result<i32> {
    if args.list_languages {
        for (code, name) in languages::SPOKEN_LANGUAGES {
            println!("{code:<5} {name}");
        }
        return Ok(0);
    }
    let input = args.input.clone().ok_or_else(|| anyhow!("missing the audio or video file to transcribe (see --help)"))?;
    if !input.is_file() {
        bail!("{}: file not found", input.display());
    }
    let language = args.language.trim().to_ascii_lowercase();
    if !languages::is_spoken(&language) {
        bail!("unknown language \"{language}\" (see --list-languages)");
    }
    let whisper = locate::whisper(args.whisper.as_deref())?;
    let model = locate::model(&args.model)?;
    let ffmpeg = locate::ffmpeg(args.ffmpeg.as_deref())?;
    if ffmpeg.is_none() && !locate::whisper_reads(&input) {
        bail!("ffmpeg not found: install it (or pass --ffmpeg) to read {}", input.display());
    }
    let format = args.format.or(args.output.as_deref().map(Format::from_path)).unwrap_or(Format::Txt);
    // Fail now on a missing output folder, not after an hour of transcription.
    if let Some(dir) = args.output.as_deref().and_then(Path::parent).filter(|d| !d.as_os_str().is_empty()) {
        if !dir.is_dir() {
            bail!("output folder does not exist: {}", dir.display());
        }
    }
    let threads = args.threads.unwrap_or_else(default_threads).max(1).to_string();

    let (tx, rx) = mpsc::unbounded_channel();
    term::forward_signals(&tx).context("could not listen for signals")?;
    let term = Term::start(tx);
    let mut s = Session {
        term,
        events: rx,
        segments: Vec::new(),
        language: None,
        progress: 0.0,
        audio_secs: None,
        started: Instant::now(),
        output: args.output.clone(),
        tail: VecDeque::new(),
    };
    let model_name = model.file_stem().map(|n| n.to_string_lossy().trim_start_matches("ggml-").to_string()).unwrap_or_default();
    s.term.note(&format!("Transcribing {} with whisper {model_name}.", input.display()));
    let work = tempfile::tempdir().context("could not create a temporary folder")?;

    // 1. 16 kHz mono WAV, the format whisper wants (ffmpeg reads anything, including video).
    let audio = match &ffmpeg {
        Some(ffmpeg) => {
            let wav = work.path().join("audio.wav");
            let mut cmd = command(ffmpeg);
            cmd.args(["-nostdin", "-hide_banner", "-loglevel", "error", "-y", "-i"])
                .arg(&input)
                .args(["-vn", "-ac", "1", "-ar", "16000", "-c:a", "pcm_s16le"])
                .arg(&wav);
            match s.supervise(cmd, Stage::Convert).await? {
                Outcome::Exited(st) if st.success() => {
                    // 16-bit mono at 16 kHz after a 44-byte header.
                    s.audio_secs = std::fs::metadata(&wav).ok().map(|m| m.len().saturating_sub(44) as f64 / 32_000.0);
                    wav
                }
                Outcome::Exited(_) => bail!("ffmpeg could not read {}: {}", input.display(), s.tail(3)),
                Outcome::Stopped(reason) => {
                    s.term.note("Stopped before transcription started; nothing to save.");
                    return Ok(reason.exit_code());
                }
            }
        }
        None => input.clone(),
    };

    // 2. Language: a quick detection pass, so Malay can be corrected to Indonesian.
    let mut spoken = language.clone();
    if language == "auto" {
        let mut cmd = command(&whisper);
        cmd.arg("-m").arg(&model).arg("-f").arg(&audio).args(["-l", "auto", "-dl", "-t", &threads]);
        match s.supervise(cmd, Stage::Detect).await? {
            Outcome::Exited(_) => match &s.language {
                Some(code) => spoken = code.clone(),
                None => s.term.note("Could not detect the language; whisper will decide while transcribing."),
            },
            Outcome::Stopped(reason) => {
                s.term.note("Stopped before transcription started; nothing to save.");
                return Ok(reason.exit_code());
            }
        }
    } else {
        s.language = Some(language.clone());
    }

    // 3. Transcribe, segment by segment.
    let mut cmd = command(&whisper);
    cmd.arg("-m").arg(&model).arg("-f").arg(&audio).args(["-l", &spoken, "-t", &threads, "-pp"]);
    if args.translate {
        cmd.arg("-tr");
    }
    let outcome = s.supervise(cmd, Stage::Transcribe).await?;
    let code = match &outcome {
        Outcome::Exited(st) if st.success() => 0,
        Outcome::Exited(st) => {
            s.term.note(&format!("whisper-cli failed ({st}): {}", s.tail(3)));
            1
        }
        Outcome::Stopped(reason) => reason.exit_code(),
    };
    s.save(format, args.translate, code == 0)?;
    if code == 0 && s.output.is_none() {
        s.term.note(&format!("Done: {} segments.", s.segments.len()));
    }
    drop(work);
    Ok(code)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session(n: usize, output: Option<&str>) -> Session {
        let (tx, rx) = mpsc::unbounded_channel();
        drop(tx);
        Session {
            term: Term::detached(),
            events: rx,
            segments: (0..n).map(|i| Segment { start: i as f64, end: i as f64 + 1.0, text: format!("s{i}") }).collect(),
            language: None,
            progress: 0.0,
            audio_secs: None,
            started: Instant::now(),
            output: output.map(PathBuf::from),
            tail: VecDeque::new(),
        }
    }

    #[test]
    fn questions_read_correctly() {
        let q = |n, out, stage, reason, paused| session(n, out).question(stage, reason, paused);
        assert_eq!(
            q(1, None, Stage::Transcribe, Reason::User, true),
            "\nPaused. Stop now? The 1 finished segment is printed above. [y/N] "
        );
        assert_eq!(
            q(3, None, Stage::Transcribe, Reason::User, false),
            "\nStop now? The 3 finished segments are printed above. [y/N] "
        );
        assert_eq!(
            q(2, Some("a.srt"), Stage::Transcribe, Reason::Terminate, true),
            "\nReceived SIGTERM. Paused. Stop and save? 2 finished segments (up to 0:02) will be written to a.srt. [y/N] "
        );
        assert_eq!(
            q(0, Some("a.srt"), Stage::Transcribe, Reason::User, true),
            "\nPaused. Stop now? Nothing has been transcribed yet. [y/N] "
        );
        assert!(q(5, Some("a.srt"), Stage::Detect, Reason::User, true).contains("Nothing has been transcribed yet"));
    }
}
