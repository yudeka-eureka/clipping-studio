//! Install heartbeat (`POST /api/telemetry/desktop-heartbeat` on the VPS), so the team can count
//! desktop installs. Sends exactly: a random install id, the app version, OS, CPU architecture,
//! and the account id when signed in. Never paths, titles, transcripts, media URLs or credentials.
//! Off when `telemetry_enabled` is false or no VPS address is set; at most once a day, plus once
//! right after signing in so the install gets linked to the account.

use std::sync::Arc;
use std::time::Duration;

use serde_json::{json, Value};

use crate::commands::auth::{signed_in_user_id, TOKEN_KEY};
use crate::error::AppResult;
use crate::state::AppState;

const INSTALL_ID_KEY: &str = "install_id";
const LAST_KEY: &str = "heartbeat_last";
const INTERVAL_SECS: i64 = 24 * 60 * 60;
const CHECK_EVERY: Duration = Duration::from_secs(60 * 60);
const FIRST_DELAY: Duration = Duration::from_secs(30);
const TIMEOUT: Duration = Duration::from_secs(15);

/// The random id of this installation, created on first use.
pub fn install_id(state: &AppState) -> AppResult<String> {
    if let Some(id) = state.db.get_setting(INSTALL_ID_KEY)?.and_then(|v| v.as_str().map(str::to_string)) {
        return Ok(id);
    }
    let id = uuid::Uuid::new_v4().to_string();
    state.db.set_setting(INSTALL_ID_KEY, &json!(id))?;
    Ok(id)
}

fn os_name() -> &'static str {
    match std::env::consts::OS {
        "macos" => "macos",
        "windows" => "windows",
        _ => "linux",
    }
}

pub fn payload(install_id: &str, user_id: Option<i64>) -> Value {
    json!({
        "install_id": install_id,
        "app_version": env!("CARGO_PKG_VERSION"),
        "os": os_name(),
        "arch": std::env::consts::ARCH,
        "user_id": user_id,
    })
}

/// Due once a day, or sooner when a signed-in account has not been reported yet.
pub fn due(last: Option<&Value>, user_id: Option<i64>, now: i64) -> bool {
    let Some(last) = last else { return true };
    let at = last["at"].as_i64().unwrap_or(0);
    let reported = last["user_id"].as_i64();
    now - at >= INTERVAL_SECS || (user_id.is_some() && user_id != reported)
}

/// Sends the heartbeat when it is enabled and due. Returns whether one was sent.
pub async fn send_if_due(state: &AppState) -> AppResult<bool> {
    let settings = state.settings()?;
    if !settings.telemetry_enabled || settings.vps_url.is_empty() {
        return Ok(false);
    }
    let user_id = signed_in_user_id(state);
    let now = chrono::Utc::now().timestamp();
    if !due(state.db.get_setting(LAST_KEY)?.as_ref(), user_id, now) {
        return Ok(false);
    }
    let mut req = state
        .http
        .post(format!("{}/api/telemetry/desktop-heartbeat", settings.vps_url))
        .timeout(TIMEOUT)
        .json(&payload(&install_id(state)?, user_id));
    // The token only proves the account id to the server; it is the same one the app signs in with.
    if user_id.is_some() {
        if let Some(token) = state.secrets.get(TOKEN_KEY)? {
            req = req.bearer_auth(token);
        }
    }
    let response = req.send().await?;
    if !response.status().is_success() {
        log::info!("heartbeat refused: HTTP {}", response.status());
        return Ok(false);
    }
    state.db.set_setting(LAST_KEY, &json!({ "at": now, "user_id": user_id }))?;
    Ok(true)
}

/// Background loop: first check shortly after start-up, then hourly (sends at most daily).
pub fn spawn(state: Arc<AppState>) {
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(FIRST_DELAY).await;
        loop {
            if let Err(err) = send_if_due(&state).await {
                log::info!("heartbeat skipped: {err}");
            }
            tokio::time::sleep(CHECK_EVERY).await;
        }
    });
}

/// Right after signing in, so the install is linked without waiting a day.
pub fn nudge(state: Arc<AppState>) {
    tauri::async_runtime::spawn(async move {
        if let Err(err) = send_if_due(&state).await {
            log::info!("heartbeat skipped: {err}");
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::testing::test_state;

    #[test]
    fn payload_has_only_the_documented_fields() {
        let p = payload("6f1c1f0e-0000-4000-8000-000000000000", Some(7));
        let mut keys: Vec<&str> = p.as_object().unwrap().keys().map(String::as_str).collect();
        keys.sort_unstable();
        assert_eq!(keys, ["app_version", "arch", "install_id", "os", "user_id"]);
        assert!(["linux", "macos", "windows"].contains(&p["os"].as_str().unwrap()));
        assert_eq!(p["user_id"], 7);
        assert_eq!(payload("x", None)["user_id"], Value::Null);
    }

    #[test]
    fn sends_daily_and_after_sign_in() {
        let now = 1_000_000;
        assert!(due(None, None, now));
        let last = json!({ "at": now - 3600, "user_id": null });
        assert!(!due(Some(&last), None, now));
        assert!(due(Some(&last), Some(5), now), "new account is reported right away");
        let last = json!({ "at": now - 3600, "user_id": 5 });
        assert!(!due(Some(&last), Some(5), now));
        assert!(due(Some(&json!({ "at": now - INTERVAL_SECS, "user_id": 5 })), Some(5), now));
    }

    #[test]
    fn install_id_is_stable() {
        let state = test_state();
        let a = install_id(&state).unwrap();
        assert_eq!(uuid::Uuid::parse_str(&a).unwrap().get_version_num(), 4);
        assert_eq!(install_id(&state).unwrap(), a);
    }

    /// Against a running backend: `CLIPPING_LIVE_VPS=http://127.0.0.1:8899 cargo test live_heartbeat -- --ignored`
    #[tokio::test]
    #[ignore]
    async fn live_heartbeat() {
        let state = test_state();
        let url = std::env::var("CLIPPING_LIVE_VPS").expect("CLIPPING_LIVE_VPS");
        state.settings().unwrap().patched(&json!({ "vps_url": url })).unwrap().save(&state.db).unwrap();
        assert!(send_if_due(&state).await.unwrap(), "first heartbeat is accepted");
        assert!(!send_if_due(&state).await.unwrap(), "not due again the same day");
        eprintln!("install_id={}", install_id(&state).unwrap());
    }

    #[tokio::test]
    async fn stays_quiet_when_disabled_or_without_a_server() {
        let state = test_state();
        // Telemetry on, but no VPS address (builds may bake one in via CLIPPING_VPS_URL).
        state.settings().unwrap().patched(&json!({ "vps_url": "" })).unwrap().save(&state.db).unwrap();
        assert!(!send_if_due(&state).await.unwrap());
        state.settings().unwrap().patched(&json!({ "vps_url": "http://127.0.0.1:9", "telemetry_enabled": false })).unwrap().save(&state.db).unwrap();
        assert!(!send_if_due(&state).await.unwrap());
        assert!(state.db.get_setting(INSTALL_ID_KEY).unwrap().is_none(), "no id is even created");
    }
}
