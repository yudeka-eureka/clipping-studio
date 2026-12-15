//! Spawning child processes the same way on every OS:
//! - `PATH` is the augmented one (so `#!/usr/bin/env node` CLIs find node),
//! - Windows children get `CREATE_NO_WINDOW` so no console window flashes,
//! - children run in their own process group (Unix) so cancelling kills the whole tree,
//! - children die with us (`kill_on_drop`).

use std::ffi::OsStr;
use std::process::{Output, Stdio};
use std::time::Duration;

use tokio_util::sync::CancellationToken;

use crate::error::{AppError, AppResult};
use crate::sys::env_path;

#[cfg(windows)]
pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub fn command(program: impl AsRef<OsStr>) -> tokio::process::Command {
    let mut cmd = tokio::process::Command::new(program);
    cmd.env("PATH", env_path::augmented_path());
    cmd.stdin(Stdio::null());
    cmd.kill_on_drop(true);
    #[cfg(windows)]
    {
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(unix)]
    {
        cmd.process_group(0);
    }
    cmd
}

pub fn std_command(program: impl AsRef<OsStr>) -> std::process::Command {
    let mut cmd = std::process::Command::new(program);
    cmd.env("PATH", env_path::augmented_path());
    cmd.stdin(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

/// Kill a child and everything it started.
pub fn kill_tree(pid: Option<u32>) {
    let Some(pid) = pid else { return };
    #[cfg(unix)]
    unsafe {
        // The child is its own group leader (process_group(0)), so -pid targets the whole tree.
        libc::killpg(pid as libc::pid_t, libc::SIGKILL);
    }
    #[cfg(windows)]
    {
        let _ = std_command("taskkill").args(["/PID", &pid.to_string(), "/T", "/F"]).output();
    }
}

/// Run to completion and capture output, killing the tree on timeout or cancellation.
pub async fn run_output(
    cmd: &mut tokio::process::Command,
    timeout: Duration,
    cancel: Option<&CancellationToken>,
) -> AppResult<Output> {
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
    let child = cmd.spawn().map_err(|e| AppError::msg(format!("Gagal menjalankan program: {e}")))?;
    let pid = child.id();
    let never = CancellationToken::new();
    let cancel = cancel.unwrap_or(&never);
    tokio::select! {
        out = child.wait_with_output() => Ok(out?),
        _ = tokio::time::sleep(timeout) => {
            kill_tree(pid);
            Err(AppError::Timeout(format!("Proses melebihi batas waktu ({} detik).", timeout.as_secs())))
        }
        _ = cancel.cancelled() => {
            kill_tree(pid);
            Err(AppError::Cancelled)
        }
    }
}

/// Last `n` non-empty lines, for error messages.
pub fn tail(text: &str, n: usize) -> String {
    let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    lines[lines.len().saturating_sub(n)..].join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tail_keeps_last_lines() {
        assert_eq!(tail("a\n\nb\nc\n", 2), "b\nc");
        assert_eq!(tail("", 3), "");
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn timeout_kills_the_process() {
        let mut cmd = command("sleep");
        cmd.arg("5");
        let started = std::time::Instant::now();
        let err = run_output(&mut cmd, Duration::from_millis(200), None).await.unwrap_err();
        assert!(matches!(err, AppError::Timeout(_)));
        assert!(started.elapsed() < Duration::from_secs(2));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn cancellation_kills_the_process() {
        let token = CancellationToken::new();
        let t2 = token.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(100)).await;
            t2.cancel();
        });
        let mut cmd = command("sleep");
        cmd.arg("5");
        let err = run_output(&mut cmd, Duration::from_secs(10), Some(&token)).await.unwrap_err();
        assert!(matches!(err, AppError::Cancelled));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn captures_output() {
        let mut cmd = command("sh");
        cmd.args(["-c", "echo out; echo err >&2"]);
        let out = run_output(&mut cmd, Duration::from_secs(5), None).await.unwrap();
        assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "out");
        assert_eq!(String::from_utf8_lossy(&out.stderr).trim(), "err");
    }
}
