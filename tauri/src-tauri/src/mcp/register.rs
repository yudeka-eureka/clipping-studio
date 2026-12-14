//! 1-click registration of the `clipping-studio --mcp` stdio server in GUI agent apps.
//!
//! Every write keeps the user's other settings: the file is parsed, one entry is merged, a
//! `.bak` copy is kept, and the new file replaces the old one atomically. A file we cannot parse
//! is never overwritten.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

use crate::error::{AppError, AppResult};
use crate::storage::paths::AppPaths;

pub const SERVER_NAME: &str = "clipping_studio";
/// Linux folders every desktop session has on PATH: a binary installed there (deb/rpm) is
/// registered by name, so the entry survives reinstalls and reads the same for every user.
const SYSTEM_BIN_DIRS: &[&str] = &["/usr/bin", "/usr/local/bin", "/bin"];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum McpTarget {
    ClaudeDesktop,
    Codex,
    Antigravity,
}

impl McpTarget {
    pub const ALL: [McpTarget; 3] = [McpTarget::ClaudeDesktop, McpTarget::Codex, McpTarget::Antigravity];

    pub fn label(self) -> &'static str {
        match self {
            McpTarget::ClaudeDesktop => "Claude Desktop",
            McpTarget::Codex => "Codex (Desktop/CLI)",
            McpTarget::Antigravity => "Antigravity",
        }
    }

    pub fn parse(raw: &str) -> AppResult<McpTarget> {
        match raw {
            "claude_desktop" => Ok(McpTarget::ClaudeDesktop),
            "codex" => Ok(McpTarget::Codex),
            "antigravity" => Ok(McpTarget::Antigravity),
            _ => Err(AppError::Invalid(format!("Target MCP tidak dikenal: {raw}"))),
        }
    }

    /// Agent id this GUI app belongs to.
    pub fn agent_id(self) -> &'static str {
        match self {
            McpTarget::ClaudeDesktop => "claude",
            McpTarget::Codex => "codex",
            McpTarget::Antigravity => "agy",
        }
    }
}

/// The command GUI apps should launch.
#[derive(Debug, Clone, Serialize)]
pub struct ServerCommand {
    pub command: String,
    pub args: Vec<String>,
    /// The same command for people to read and paste into a terminal: the home folder as `~`
    /// (`%USERPROFILE%` on Windows) instead of this user's own path.
    pub display: String,
}

/// The file other apps should start. Inside an AppImage that is the `.AppImage` itself: the
/// running executable sits in a mount point that changes every launch.
fn launch_path() -> AppResult<PathBuf> {
    if cfg!(target_os = "linux") {
        if let Some(appimage) = std::env::var_os("APPIMAGE").map(PathBuf::from).filter(|p| p.is_file()) {
            return Ok(appimage);
        }
    }
    let exe = std::env::current_exe()?;
    Ok(exe.canonicalize().unwrap_or(exe))
}

/// `/usr/bin/clipping-studio` → `clipping-studio`; anything else stays a full path.
fn command_for(exe: &Path, linux: bool) -> String {
    match (exe.parent(), exe.file_name()) {
        (Some(dir), Some(name)) if linux && SYSTEM_BIN_DIRS.iter().any(|d| Path::new(d) == dir) => {
            name.to_string_lossy().into_owned()
        }
        _ => exe.to_string_lossy().into_owned(),
    }
}

/// `--data-dir` is only written when the data lives somewhere other than the standard folder.
fn args_for(data_dir: &Path, standard: &Path) -> Vec<String> {
    let mut args = vec!["--mcp".to_string()];
    if data_dir != standard {
        args.push("--data-dir".into());
        args.push(data_dir.to_string_lossy().into_owned());
    }
    args
}

/// One shell word, with the home folder shortened (`~/…` or `%USERPROFILE%\…`).
fn display_word(word: &str, home: Option<&Path>, windows: bool) -> String {
    let (prefix, rest) = match home.and_then(|h| Path::new(word).strip_prefix(h).ok()) {
        Some(rest) if !rest.as_os_str().is_empty() => {
            (if windows { "%USERPROFILE%\\" } else { "~/" }, rest.to_string_lossy().into_owned())
        }
        _ => ("", word.to_string()),
    };
    let plain = |c: char| c.is_ascii_alphanumeric() || "-_./:%\\+=@,".contains(c);
    if rest.chars().all(plain) {
        return format!("{prefix}{rest}");
    }
    if windows {
        format!("\"{prefix}{rest}\"")
    } else {
        // `~` only expands outside quotes, so the quotes start after `~/`.
        format!("{prefix}'{}'", rest.replace('\'', "'\\''"))
    }
}

fn display_for(command: &str, args: &[String], home: Option<&Path>, windows: bool) -> String {
    std::iter::once(command)
        .chain(args.iter().map(String::as_str))
        .map(|word| display_word(word, home, windows))
        .collect::<Vec<_>>()
        .join(" ")
}

/// The data folder an MCP command line points at (`--data-dir`, else the standard one).
fn data_dir_of(args: &[String], standard: &Path) -> PathBuf {
    args.iter()
        .position(|a| a == "--data-dir")
        .and_then(|i| args.get(i + 1))
        .map(PathBuf::from)
        .unwrap_or_else(|| standard.to_path_buf())
}

/// A registered command as a file: names are looked up like the GUI app would (system dirs),
/// paths are canonicalized; a file that is gone stays as written.
fn resolve_program(command: &str) -> PathBuf {
    let path = Path::new(command);
    let found = if path.components().count() == 1 {
        SYSTEM_BIN_DIRS.iter().map(|d| Path::new(d).join(command)).find(|p| p.is_file())
    } else {
        None
    };
    let path = found.unwrap_or_else(|| path.to_path_buf());
    path.canonicalize().unwrap_or(path)
}

impl ServerCommand {
    pub fn current(data_dir: &Path) -> AppResult<ServerCommand> {
        let linux = cfg!(target_os = "linux");
        let command = command_for(&launch_path()?, linux);
        let args = args_for(data_dir, &AppPaths::standard_data_dir());
        let display = display_for(&command, &args, dirs::home_dir().as_deref(), cfg!(windows));
        Ok(ServerCommand { command, args, display })
    }

    /// Whether a registered entry starts this app on this data folder. Entries left by another
    /// copy (a dev build, an AppImage's old mount point, a moved install) do not.
    pub fn matches(&self, command: &str, args: &[String]) -> bool {
        let standard = AppPaths::standard_data_dir();
        args.iter().any(|a| a == "--mcp")
            && resolve_program(command) == resolve_program(&self.command)
            && data_dir_of(args, &standard) == data_dir_of(&self.args, &standard)
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct TargetStatus {
    pub target: McpTarget,
    pub label: &'static str,
    /// The app (or its config folder) exists on this machine.
    pub detected: bool,
    pub registered: bool,
    /// Registered, but for another copy of Clipping Studio (Connect again updates it).
    pub stale: bool,
    pub config_path: Option<String>,
    /// When this app last connected, and the name it reported (see `mcp::clients`).
    pub last_seen: Option<f64>,
    pub client: Option<String>,
}

fn home() -> PathBuf {
    dirs::home_dir().unwrap_or_else(|| PathBuf::from("."))
}

pub fn claude_desktop_dir() -> PathBuf {
    if cfg!(target_os = "macos") {
        home().join("Library/Application Support/Claude")
    } else if cfg!(windows) {
        std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(|| home().join("AppData/Roaming")).join("Claude")
    } else {
        dirs::config_dir().unwrap_or_else(|| home().join(".config")).join("Claude")
    }
}

pub fn codex_home() -> PathBuf {
    std::env::var_os("CODEX_HOME").map(PathBuf::from).unwrap_or_else(|| home().join(".codex"))
}

pub fn antigravity_mcp_config() -> PathBuf {
    home().join(".gemini").join("config").join("mcp_config.json")
}

pub fn config_path(target: McpTarget) -> PathBuf {
    match target {
        McpTarget::ClaudeDesktop => claude_desktop_dir().join("claude_desktop_config.json"),
        McpTarget::Codex => codex_home().join("config.toml"),
        McpTarget::Antigravity => antigravity_mcp_config(),
    }
}

fn detected(target: McpTarget) -> bool {
    match target {
        McpTarget::ClaudeDesktop => {
            claude_desktop_dir().is_dir() || (cfg!(target_os = "macos") && Path::new("/Applications/Claude.app").exists())
        }
        McpTarget::Codex => config_path(McpTarget::Codex).is_file() || codex_home().join("auth.json").is_file(),
        McpTarget::Antigravity => {
            home().join(".gemini").join("antigravity-cli").is_dir()
                || home().join(".gemini").join("antigravity").is_dir()
                || (cfg!(target_os = "macos") && Path::new("/Applications/Antigravity.app").exists())
        }
    }
}

/// Our entry in a target's config file: `Some((command, args))` when present.
fn registered_entry(target: McpTarget, path: &Path) -> Option<(String, Vec<String>)> {
    match target {
        McpTarget::Codex => {
            let doc = fs::read_to_string(path).ok()?.parse::<toml_edit::DocumentMut>().ok()?;
            let entry = doc.get("mcp_servers")?.get(SERVER_NAME)?;
            let command = entry.get("command").and_then(|c| c.as_str()).unwrap_or("").to_string();
            let args = entry
                .get("args")
                .and_then(|a| a.as_array())
                .map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_string)).collect())
                .unwrap_or_default();
            Some((command, args))
        }
        _ => {
            let root = read_json(path).ok().flatten()?;
            let entry = root.get("mcpServers")?.get(SERVER_NAME)?;
            let command = entry.get("command").and_then(Value::as_str).unwrap_or("").to_string();
            let args = entry
                .get("args")
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_string)).collect())
                .unwrap_or_default();
            Some((command, args))
        }
    }
}

/// `current`: the command this app would register now, to spot entries for another copy.
pub fn status(target: McpTarget, current: Option<&ServerCommand>) -> TargetStatus {
    let path = config_path(target);
    let entry = registered_entry(target, &path);
    let stale = match (&entry, current) {
        (Some((command, args)), Some(current)) => !current.matches(command, args),
        _ => false,
    };
    TargetStatus {
        target,
        label: target.label(),
        detected: detected(target) || path.is_file(),
        registered: entry.is_some(),
        stale,
        config_path: Some(path.to_string_lossy().into_owned()),
        last_seen: None,
        client: None,
    }
}

fn read_json(path: &Path) -> AppResult<Option<Value>> {
    match fs::read_to_string(path) {
        Ok(raw) if raw.trim().is_empty() => Ok(Some(json!({}))),
        Ok(raw) => serde_json::from_str(&raw).map(Some).map_err(|e| {
            AppError::Invalid(format!(
                "{} berisi JSON yang tidak valid ({e}). Perbaiki dulu file itu; Clipping Studio tidak akan menimpanya.",
                path.display()
            ))
        }),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

/// Write via a temp file + rename, keeping a `.bak` of the previous version.
fn write_atomic(path: &Path, contents: &[u8]) -> AppResult<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    if path.is_file() {
        let mut bak = path.as_os_str().to_owned();
        bak.push(".bak");
        fs::copy(path, PathBuf::from(bak))?;
    }
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".clipping-studio.tmp");
    let tmp = PathBuf::from(tmp);
    fs::write(&tmp, contents)?;
    fs::rename(&tmp, path).inspect_err(|_| {
        let _ = fs::remove_file(&tmp);
    })?;
    Ok(())
}

/// Merge (or remove) our entry in a `{ "mcpServers": { ... } }` JSON file.
pub fn merge_json(path: &Path, server: Option<&ServerCommand>) -> AppResult<()> {
    let mut root = read_json(path)?.unwrap_or_else(|| json!({}));
    let obj = root
        .as_object_mut()
        .ok_or_else(|| AppError::Invalid(format!("{} bukan objek JSON.", path.display())))?;
    let servers = obj.entry("mcpServers").or_insert_with(|| Value::Object(Map::new()));
    let servers = servers
        .as_object_mut()
        .ok_or_else(|| AppError::Invalid(format!("`mcpServers` di {} bukan objek.", path.display())))?;
    match server {
        Some(cmd) => {
            servers.insert(SERVER_NAME.into(), json!({ "command": cmd.command, "args": cmd.args }));
        }
        None => {
            if servers.remove(SERVER_NAME).is_none() {
                return Ok(());
            }
        }
    }
    let mut text = serde_json::to_string_pretty(&root)?;
    text.push('\n');
    write_atomic(path, text.as_bytes())
}

/// Merge (or remove) `[mcp_servers.clipping_studio]` in Codex's `config.toml`, keeping comments.
pub fn merge_codex_toml(path: &Path, server: Option<&ServerCommand>) -> AppResult<()> {
    let raw = match fs::read_to_string(path) {
        Ok(raw) => raw,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(e.into()),
    };
    let mut doc: toml_edit::DocumentMut = raw.parse().map_err(|e| {
        AppError::Invalid(format!(
            "{} tidak bisa dibaca sebagai TOML ({e}). Perbaiki dulu file itu; Clipping Studio tidak akan menimpanya.",
            path.display()
        ))
    })?;
    match server {
        Some(cmd) => {
            if doc.get("mcp_servers").is_none() {
                let mut table = toml_edit::Table::new();
                table.set_implicit(true);
                doc.insert("mcp_servers", toml_edit::Item::Table(table));
            }
            let servers = doc["mcp_servers"]
                .as_table_mut()
                .ok_or_else(|| AppError::Invalid("`mcp_servers` di config.toml bukan tabel.".into()))?;
            let mut entry = toml_edit::Table::new();
            entry.insert("command", toml_edit::value(cmd.command.clone()));
            let mut args = toml_edit::Array::new();
            for arg in &cmd.args {
                args.push(arg.clone());
            }
            entry.insert("args", toml_edit::value(args));
            servers.insert(SERVER_NAME, toml_edit::Item::Table(entry));
        }
        None => {
            let removed = doc.get_mut("mcp_servers").and_then(|s| s.as_table_mut()).and_then(|s| s.remove(SERVER_NAME));
            if removed.is_none() {
                return Ok(());
            }
        }
    }
    write_atomic(path, doc.to_string().as_bytes())
}

/// Register (`Some`) or remove (`None`) the server for one target.
/// For Antigravity, `agy mcp add/remove` is preferred when the CLI is installed.
pub async fn apply(target: McpTarget, server: Option<&ServerCommand>, agy_bin: Option<&Path>) -> AppResult<()> {
    match target {
        McpTarget::ClaudeDesktop => merge_json(&config_path(target), server),
        McpTarget::Codex => merge_codex_toml(&config_path(target), server),
        McpTarget::Antigravity => match agy_bin {
            Some(bin) => agy_cli(bin, server).await,
            None => merge_json(&config_path(target), server),
        },
    }
}

async fn agy_cli(bin: &Path, server: Option<&ServerCommand>) -> AppResult<()> {
    let mut cmd = crate::sys::process::command(bin);
    cmd.arg("mcp");
    match server {
        // Flags must come before the name; `--` lets our own `--mcp` args through.
        Some(s) => {
            cmd.args(["add", SERVER_NAME, "--", &s.command]).args(&s.args);
        }
        None => {
            cmd.args(["remove", SERVER_NAME]);
        }
    }
    let out = crate::sys::process::run_output(&mut cmd, std::time::Duration::from_secs(20), None).await?;
    if out.status.success() {
        return Ok(());
    }
    let err = String::from_utf8_lossy(&out.stderr);
    let text = if err.trim().is_empty() { String::from_utf8_lossy(&out.stdout).into_owned() } else { err.into_owned() };
    // Removing something that is not there is fine.
    if server.is_none() && text.to_lowercase().contains("not found") {
        return Ok(());
    }
    Err(AppError::msg(format!("agy mcp gagal: {}", crate::sys::process::tail(&text, 3))))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A path inside a fresh temp folder; keep the guard alive for the test's duration.
    fn tmp(name: &str) -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(name);
        (dir, path)
    }

    fn server() -> ServerCommand {
        ServerCommand {
            command: "/Apps/Clipping Studio/clipping-studio".into(),
            args: vec!["--mcp".into()],
            display: String::new(),
        }
    }

    #[test]
    fn installed_copies_register_without_this_machines_paths() {
        assert_eq!(command_for(Path::new("/usr/bin/clipping-studio"), true), "clipping-studio");
        assert_eq!(command_for(Path::new("/usr/bin/clipping-studio"), false), "/usr/bin/clipping-studio");
        assert_eq!(
            command_for(Path::new("/home/u/Apps/Clipping_Studio.AppImage"), true),
            "/home/u/Apps/Clipping_Studio.AppImage"
        );
        let standard = Path::new("/home/u/.local/share/com.clippingstudio.desktop");
        assert_eq!(args_for(standard, standard), ["--mcp"]);
        assert_eq!(args_for(Path::new("/data/cs"), standard), ["--mcp", "--data-dir", "/data/cs"]);
    }

    #[test]
    fn shown_command_uses_the_home_folder_not_the_users_path() {
        let home = Path::new("/home/someone");
        let args = vec!["--mcp".to_string()];
        assert_eq!(
            display_for("/home/someone/Apps/Clipping_Studio.AppImage", &args, Some(home), false),
            "~/Apps/Clipping_Studio.AppImage --mcp"
        );
        assert_eq!(
            display_for("/home/someone/My Apps/clipping-studio", &args, Some(home), false),
            "~/'My Apps/clipping-studio' --mcp"
        );
        assert_eq!(display_for("clipping-studio", &args, Some(home), false), "clipping-studio --mcp");
        assert_eq!(
            display_for("/Applications/Clipping Studio.app/Contents/MacOS/clipping-studio", &args, Some(home), false),
            "'/Applications/Clipping Studio.app/Contents/MacOS/clipping-studio' --mcp"
        );
        let win_home = Path::new(r"C:\Users\someone");
        if cfg!(windows) {
            assert_eq!(
                display_for(r"C:\Users\someone\AppData\Local\Clipping Studio\clipping-studio.exe", &args, Some(win_home), true),
                r#""%USERPROFILE%\AppData\Local\Clipping Studio\clipping-studio.exe" --mcp"#
            );
        }
    }

    #[test]
    fn entries_for_another_copy_are_stale() {
        let (_guard, dir) = tmp("bin");
        fs::create_dir_all(&dir).unwrap();
        let here = dir.join("clipping-studio");
        fs::write(&here, b"").unwrap();
        let current = ServerCommand { command: here.to_string_lossy().into(), args: vec!["--mcp".into()], display: String::new() };
        let mcp = vec!["--mcp".to_string()];
        assert!(current.matches(&current.command, &mcp));
        let standard = AppPaths::standard_data_dir().to_string_lossy().into_owned();
        let explicit = vec!["--mcp".to_string(), "--data-dir".into(), standard];
        assert!(current.matches(&current.command, &explicit), "the standard folder, written out, is the same");
        assert!(!current.matches("/tmp/.mount_gone/usr/bin/clipping-studio", &mcp), "old AppImage mount");
        assert!(!current.matches(&current.command, &["--mcp".into(), "--data-dir".into(), "/elsewhere".into()]));
        assert!(!current.matches(&current.command, &[]), "not started as an MCP server");
    }

    #[test]
    fn status_reads_back_the_registered_command() {
        let (_guard, path) = tmp("claude_desktop_config.json");
        merge_json(&path, Some(&server())).unwrap();
        let (command, args) = registered_entry(McpTarget::ClaudeDesktop, &path).unwrap();
        assert_eq!(command, "/Apps/Clipping Studio/clipping-studio");
        assert_eq!(args, ["--mcp"]);
        let (_guard_toml, toml) = tmp("config.toml");
        merge_codex_toml(&toml, Some(&server())).unwrap();
        assert_eq!(registered_entry(McpTarget::Codex, &toml).unwrap().1, ["--mcp"]);
        assert!(registered_entry(McpTarget::Codex, Path::new("/nonexistent/config.toml")).is_none());
    }

    #[test]
    fn json_merge_keeps_other_servers_and_settings() {
        let (_guard_path, path) = tmp("claude_desktop_config.json");
        fs::write(&path, r#"{"globalShortcut":"Ctrl+Space","mcpServers":{"fs":{"command":"npx","args":["x"]}}}"#).unwrap();
        merge_json(&path, Some(&server())).unwrap();
        let v: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(v["globalShortcut"], "Ctrl+Space");
        assert_eq!(v["mcpServers"]["fs"]["command"], "npx");
        assert_eq!(v["mcpServers"][SERVER_NAME]["args"], json!(["--mcp"]));
        assert!(path.with_extension("json.bak").is_file());

        merge_json(&path, None).unwrap();
        let v: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        assert!(v["mcpServers"].get(SERVER_NAME).is_none());
        assert_eq!(v["mcpServers"]["fs"]["command"], "npx");
    }

    #[test]
    fn json_merge_creates_missing_file_and_refuses_broken_ones() {
        let (_guard_path, path) = tmp("new/claude_desktop_config.json");
        merge_json(&path, Some(&server())).unwrap();
        assert!(fs::read_to_string(&path).unwrap().contains(SERVER_NAME));

        let (_guard_broken, broken) = tmp("broken.json");
        fs::write(&broken, "{ not json").unwrap();
        assert!(merge_json(&broken, Some(&server())).is_err());
        assert_eq!(fs::read_to_string(&broken).unwrap(), "{ not json");
    }

    #[test]
    fn codex_toml_merge_keeps_comments_and_tables() {
        let (_guard_path, path) = tmp("config.toml");
        fs::write(&path, "# my settings\nmodel = \"o-something\"\n\n[mcp_servers.docs]\ncommand = \"docs-mcp\"\n").unwrap();
        merge_codex_toml(&path, Some(&server())).unwrap();
        let raw = fs::read_to_string(&path).unwrap();
        assert!(raw.contains("# my settings") && raw.contains("[mcp_servers.docs]"));
        let doc: toml_edit::DocumentMut = raw.parse().unwrap();
        assert_eq!(doc["mcp_servers"][SERVER_NAME]["command"].as_str(), Some("/Apps/Clipping Studio/clipping-studio"));
        assert_eq!(doc["model"].as_str(), Some("o-something"));

        merge_codex_toml(&path, None).unwrap();
        let doc: toml_edit::DocumentMut = fs::read_to_string(&path).unwrap().parse().unwrap();
        assert!(doc["mcp_servers"].get(SERVER_NAME).is_none());
        assert!(doc["mcp_servers"].get("docs").is_some());
    }

    #[test]
    fn codex_toml_merge_into_empty_file() {
        let (_guard_path, path) = tmp("config.toml");
        merge_codex_toml(&path, Some(&server())).unwrap();
        let raw = fs::read_to_string(&path).unwrap();
        assert!(raw.contains("[mcp_servers.clipping_studio]"), "{raw}");
    }
}
