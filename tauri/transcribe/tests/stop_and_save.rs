//! The real binary against a fake whisper-cli that prints a segment every 0.3 s.
//! Without a terminal nobody can answer the stop question, so signals save and stop right away.
//! The interactive prompt (Esc / Ctrl+C / SIGTERM with a terminal) is covered by `tests/pty_test.py`.
#![cfg(unix)]

use std::io::{BufRead, BufReader};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const FAKE_WHISPER: &str = include_str!("fixtures/fake-whisper.sh");

const FAKE_FFMPEG: &str = include_str!("fixtures/fake-ffmpeg.sh");

struct Fixture {
    dir: tempfile::TempDir,
}

impl Fixture {
    fn new() -> Fixture {
        let dir = tempfile::tempdir().unwrap();
        for (name, body) in [("whisper", FAKE_WHISPER), ("ffmpeg", FAKE_FFMPEG)] {
            let path = dir.path().join(name);
            std::fs::write(&path, body).unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        std::fs::write(dir.path().join("ggml-test.bin"), b"model").unwrap();
        std::fs::write(dir.path().join("talk.mp4"), b"video").unwrap();
        Fixture { dir }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    fn command(&self, extra: &[&str]) -> Command {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_clipping-transcribe"));
        cmd.arg(self.path("talk.mp4"))
            .arg("--whisper")
            .arg(self.path("whisper"))
            .arg("--ffmpeg")
            .arg(self.path("ffmpeg"))
            .arg("-m")
            .arg(self.path("ggml-test.bin"))
            .args(extra)
            .env("FAKE_LOG", self.path("calls.log"))
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        cmd
    }

    fn calls(&self) -> String {
        std::fs::read_to_string(self.path("calls.log")).unwrap_or_default()
    }
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// Start, wait for `after` transcript lines on stdout, send `signal`, return (exit code, stdout lines, stderr).
fn stop_after(fx: &Fixture, extra: &[&str], after: usize, signal: i32) -> (i32, Vec<String>, String) {
    let mut child = fx.command(extra).env("FAKE_SEGMENTS", "20").spawn().unwrap();
    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
    let mut seen = Vec::new();
    while seen.len() < after {
        seen.push(lines.next().unwrap().unwrap());
    }
    // SAFETY: kill(2) on our own child.
    assert_eq!(unsafe { libc::kill(child.id() as libc::pid_t, signal) }, 0);
    seen.extend(lines.map_while(Result::ok));
    let out = child.wait_with_output().unwrap();
    (out.status.code().unwrap_or(-1), seen, String::from_utf8_lossy(&out.stderr).into_owned())
}

#[test]
fn transcribes_to_srt_and_corrects_malay_to_indonesian() {
    let fx = Fixture::new();
    let srt = fx.path("out.srt");
    let out = fx.command(&["-o", srt.to_str().unwrap()]).env("FAKE_SEGMENTS", "3").env("FAKE_DELAY", "0").output().unwrap();
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(0), "{stderr}");
    assert!(stderr.contains("Language: Indonesian (id), 61.2% sure"), "{stderr}");
    assert!(stderr.contains("Saved 3 segments (up to 0:03)"), "{stderr}");
    assert_eq!(read(&srt).matches(" --> ").count(), 3);
    assert!(read(&srt).starts_with("1\n00:00:00,000 --> 00:00:00,500\nsegment 0\n"));
    // Detection pass first, then the real run in Indonesian.
    let calls = fx.calls();
    assert!(calls.lines().next().unwrap().contains("-l auto -dl"), "{calls}");
    assert!(calls.lines().nth(1).unwrap().contains("-l id"), "{calls}");
    // Piped stdout gets the plain transcript.
    assert_eq!(String::from_utf8_lossy(&out.stdout), "segment 0\nsegment 1\nsegment 2\n");
}

#[test]
fn sigterm_without_a_terminal_saves_the_finished_part() {
    let fx = Fixture::new();
    let json = fx.path("out.json");
    let (code, seen, stderr) = stop_after(&fx, &["-l", "ja", "-o", json.to_str().unwrap()], 2, libc::SIGTERM);
    assert_eq!(code, 143, "{stderr}");
    assert!(stderr.contains("Saved the finished part"), "{stderr}");
    let saved: serde_json::Value = serde_json::from_str(&read(&json)).unwrap();
    assert_eq!(saved["complete"], false);
    assert_eq!(saved["language"], "ja");
    // Everything shown on screen is in the file, and whisper did not run to the end.
    let n = saved["segments"].as_array().unwrap().len();
    assert_eq!(n, seen.len(), "{stderr}");
    assert!((2..20).contains(&n), "{n}");
    // A fixed language skips detection.
    assert!(!fx.calls().contains("-dl"));
    assert!(!fx.path("out.json.part").exists());
}

#[test]
fn sigint_without_a_terminal_saves_and_exits_130() {
    let fx = Fixture::new();
    let txt = fx.path("out.txt");
    let (code, seen, stderr) = stop_after(&fx, &["-l", "en", "-o", txt.to_str().unwrap()], 3, libc::SIGINT);
    assert_eq!(code, 130, "{stderr}");
    assert_eq!(read(&txt).lines().count(), seen.len());
}

#[test]
fn stopping_before_any_segment_writes_nothing() {
    let fx = Fixture::new();
    let srt = fx.path("out.srt");
    let child = fx.command(&["-l", "en", "-o", srt.to_str().unwrap()]).env("FAKE_START_DELAY", "5").spawn().unwrap();
    std::thread::sleep(std::time::Duration::from_millis(500));
    // SAFETY: kill(2) on our own child.
    unsafe { libc::kill(child.id() as libc::pid_t, libc::SIGTERM) };
    let out = child.wait_with_output().unwrap();
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(143), "{stderr}");
    assert!(stderr.contains("Nothing was transcribed yet, so no file was written."), "{stderr}");
    assert!(!srt.exists());
}

#[test]
fn rejects_bad_input_early() {
    let fx = Fixture::new();
    let out = fx.command(&["-l", "xx"]).output().unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&out.stderr).contains("unknown language \"xx\""));
    let out = fx.command(&["-o", "/no/such/folder/out.srt"]).output().unwrap();
    assert!(String::from_utf8_lossy(&out.stderr).contains("output folder does not exist"));
    // whisper must never have been started.
    assert!(fx.calls().is_empty());
}
