//! Entry points that run without a window: `--doctor`, `--version` (and `--mcp`, see `mcp`).

use std::path::PathBuf;
use std::sync::Arc;

use crate::events::NoopEvents;
use crate::state::AppState;
use crate::storage::paths::AppPaths;

/// Returns the exit code when `args` asked for a headless mode, `None` to start the GUI.
pub fn run(args: &[String]) -> Option<i32> {
    match args.first().map(String::as_str)? {
        "--version" | "-V" => {
            println!("clipping-studio {}", env!("CARGO_PKG_VERSION"));
            Some(0)
        }
        "--doctor" => Some(block_on(doctor())),
        "--mcp" => Some(block_on(mcp(data_dir_arg(&args[1..])))),
        _ => None,
    }
}

/// `--data-dir <path>` (written by the MCP registration so GUI apps reach the same database).
fn data_dir_arg(args: &[String]) -> Option<PathBuf> {
    let pos = args.iter().position(|a| a == "--data-dir")?;
    args.get(pos + 1).filter(|p| !p.is_empty()).map(PathBuf::from)
}

/// The MCP stdio server. stdout is reserved for protocol messages.
async fn mcp(data_dir: Option<PathBuf>) -> i32 {
    let dir = data_dir.unwrap_or_else(AppPaths::default_data_dir);
    let state = match AppState::new(dir, Arc::new(NoopEvents)) {
        Ok(state) => state,
        Err(err) => {
            eprintln!("clipping-studio mcp: {err}");
            return 1;
        }
    };
    crate::mcp::server::serve(state).await
}

fn block_on(fut: impl std::future::Future<Output = i32>) -> i32 {
    match tokio::runtime::Builder::new_multi_thread().enable_all().build() {
        Ok(rt) => rt.block_on(fut),
        Err(err) => {
            eprintln!("tokio runtime: {err}");
            1
        }
    }
}

pub fn headless_state() -> Result<Arc<AppState>, String> {
    crate::sys::env_path::warm_up();
    AppState::new(AppPaths::default_data_dir(), Arc::new(NoopEvents)).map_err(|e| e.to_string())
}

/// Print the System Doctor report as JSON (handy for CI and bug reports).
async fn doctor() -> i32 {
    let state = match headless_state() {
        Ok(state) => state,
        Err(err) => {
            eprintln!("{err}");
            return 1;
        }
    };
    let report = crate::doctor::run(&state, crate::doctor::Lang::parse(std::env::var("LANG").ok().as_deref())).await;
    match serde_json::to_string_pretty(&report) {
        Ok(text) => {
            println!("{text}");
            0
        }
        Err(err) => {
            eprintln!("{err}");
            1
        }
    }
}
