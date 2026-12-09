//! The `PATH` used to find and run external tools.
//!
//! Apps started from Finder, the Dock, a .desktop launcher, or the Start menu don't inherit the
//! user's shell setup, so `~/.local/bin`, Homebrew, nvm, bun, etc. are missing from `PATH`.
//! We merge, in order:
//! 1. the PATH printed by the user's login + interactive shell (macOS/Linux),
//! 2. this process's own PATH,
//! 3. well-known per-user install folders that exist on disk.
//!
//! The shell probe takes up to a few seconds, so `warm_up()` starts it in the background at launch.

use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::OnceLock;
#[cfg(unix)]
use std::time::{Duration, Instant};

static AUGMENTED: OnceLock<OsString> = OnceLock::new();

pub fn warm_up() {
    std::thread::spawn(|| {
        augmented_path();
    });
}

pub fn augmented_path() -> &'static OsString {
    AUGMENTED.get_or_init(|| {
        let mut dirs: Vec<PathBuf> = Vec::new();
        #[cfg(unix)]
        dirs.extend(login_shell_path().unwrap_or_default());
        if let Some(path) = std::env::var_os("PATH") {
            dirs.extend(std::env::split_paths(&path));
        }
        dirs.extend(extra_dirs().into_iter().filter(|d| d.is_dir()));
        let mut seen = std::collections::HashSet::new();
        dirs.retain(|d| !d.as_os_str().is_empty() && seen.insert(d.clone()));
        std::env::join_paths(dirs).unwrap_or_else(|_| std::env::var_os("PATH").unwrap_or_default())
    })
}

pub fn path_dirs() -> Vec<PathBuf> {
    std::env::split_paths(augmented_path()).collect()
}

/// Find an executable on the augmented PATH (honours PATHEXT on Windows: `claude.cmd`).
pub fn which(name: &str) -> Option<PathBuf> {
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    which::which_in(name, Some(augmented_path()), cwd).ok()
}

#[cfg(unix)]
fn login_shell_path() -> Option<Vec<PathBuf>> {
    use std::process::{Command, Stdio};

    let shell = std::env::var("SHELL").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| {
        if cfg!(target_os = "macos") { "/bin/zsh".into() } else { "/bin/bash".into() }
    });
    // Markers survive motd banners and prompt themes that print during an interactive login.
    let script = r#"printf '__CS_PATH_START__%s__CS_PATH_END__' "$PATH""#;
    let mut child = Command::new(&shell)
        .args(["-l", "-i", "-c", script])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let deadline = Instant::now() + Duration::from_secs(4);
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(40)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                log::warn!("login shell PATH probe timed out ({shell})");
                return None;
            }
        }
    }
    let mut out = String::new();
    use std::io::Read;
    child.stdout.take()?.read_to_string(&mut out).ok()?;
    parse_marked_path(&out)
}

fn parse_marked_path(out: &str) -> Option<Vec<PathBuf>> {
    let start = out.find("__CS_PATH_START__")? + "__CS_PATH_START__".len();
    let end = out[start..].find("__CS_PATH_END__")? + start;
    let raw = &out[start..end];
    Some(std::env::split_paths(raw).filter(|p| !p.as_os_str().is_empty()).collect())
}

fn extra_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    let Some(home) = dirs::home_dir() else { return dirs };
    #[cfg(unix)]
    {
        for rel in [
            ".local/bin",
            ".npm-global/bin",
            ".bun/bin",
            ".cargo/bin",
            ".deno/bin",
            ".volta/bin",
            ".yarn/bin",
            ".local/share/pnpm",
            "Library/pnpm",
            ".gemini/antigravity-cli/bin",
        ] {
            dirs.push(home.join(rel));
        }
        for abs in ["/opt/homebrew/bin", "/opt/homebrew/sbin", "/usr/local/bin", "/snap/bin"] {
            dirs.push(PathBuf::from(abs));
        }
        // nvm installs one folder per Node version; newest first.
        if let Ok(entries) = std::fs::read_dir(home.join(".nvm/versions/node")) {
            let mut versions: Vec<PathBuf> = entries.flatten().map(|e| e.path().join("bin")).collect();
            versions.sort();
            versions.reverse();
            dirs.extend(versions);
        }
    }
    #[cfg(windows)]
    {
        if let Some(appdata) = std::env::var_os("APPDATA") {
            dirs.push(PathBuf::from(&appdata).join("npm"));
        }
        if let Some(local) = std::env::var_os("LOCALAPPDATA") {
            let local = PathBuf::from(local);
            dirs.push(local.join("Microsoft").join("WinGet").join("Links"));
            dirs.push(local.join("Programs").join("Antigravity").join("bin"));
        }
        for rel in [".local\\bin", "scoop\\shims", ".bun\\bin", ".cargo\\bin", ".deno\\bin"] {
            dirs.push(home.join(rel));
        }
        dirs.push(PathBuf::from("C:\\ProgramData\\chocolatey\\bin"));
    }
    dirs
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_marked_output_with_noise() {
        let out = "Welcome!\n\x1b[32mprompt\x1b[0m __CS_PATH_START__/a/bin:/b/bin__CS_PATH_END__ trailing";
        let dirs = parse_marked_path(out).unwrap();
        assert_eq!(dirs, vec![PathBuf::from("/a/bin"), PathBuf::from("/b/bin")]);
        assert!(parse_marked_path("no markers").is_none());
    }

    #[test]
    fn augmented_path_contains_process_path() {
        let path = augmented_path();
        assert!(!path.is_empty());
        if let Some(own) = std::env::var_os("PATH") {
            let first = std::env::split_paths(&own).next().unwrap();
            assert!(std::env::split_paths(path).any(|p| p == first));
        }
    }
}
