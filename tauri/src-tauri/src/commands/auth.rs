//! Sign-in against the Clipping Studio VPS (`/api/auth/*`).
//!
//! Browse-first: projects, Studio presets and Settings work signed out; creating, retrying,
//! rerendering and publishing need an account (`require_auth`). The JWT lives only in the OS
//! keychain (it never reaches the webview). A non-sensitive profile (id, username, display name,
//! avatar) is cached in SQLite so signed-in users keep working offline.

use std::sync::Arc;
use std::time::Duration;

use serde_json::{json, Value};
use tauri::State;

use crate::error::{AppError, AppResult};
use crate::state::AppState;

pub const TOKEN_KEY: &str = "auth:token";
const USER_KEY: &str = "auth_user";
const REQUEST_TIMEOUT: Duration = Duration::from_secs(20);

/// Debug builds only: `CLIPPING_STUDIO_DEV_AUTH=1` skips the sign-in gate for local testing.
fn dev_bypass() -> bool {
    cfg!(debug_assertions) && std::env::var_os("CLIPPING_STUDIO_DEV_AUTH").is_some()
}

/// Gate for actions that start work. `action` completes "Silakan masuk terlebih dahulu untuk …".
pub fn require_auth(state: &AppState, action: &str) -> AppResult<()> {
    if dev_bypass() || state.secrets.has(TOKEN_KEY) {
        Ok(())
    } else {
        Err(AppError::AuthRequired(action.to_string()))
    }
}

/// The user object the frontend gets: VPS fields minus the account's credential token.
fn public_user(user: &Value) -> Value {
    let mut user = user.clone();
    if let Value::Object(map) = &mut user {
        map.remove("credential_token");
    }
    user
}

fn cached_profile(user: &Value) -> Value {
    json!({
        "id": user.get("id").cloned().unwrap_or(Value::Null),
        "username": user.get("username").cloned().unwrap_or(Value::Null),
        "display_name": user.get("display_name").cloned().unwrap_or(Value::Null),
        "avatar_url": user.get("avatar_url").cloned().unwrap_or(Value::Null),
    })
}

fn server_url(state: &AppState) -> AppResult<String> {
    if state.server_url.is_empty() {
        return Err(AppError::Invalid("Aplikasi ini dibuat tanpa alamat server akun.".into()));
    }
    Ok(state.server_url.clone())
}

/// `detail` from a FastAPI error body, else the raw text.
fn error_detail(status: reqwest::StatusCode, body: &str) -> String {
    let parsed: Option<Value> = serde_json::from_str(body).ok();
    let detail = parsed
        .as_ref()
        .and_then(|v| v.get("detail").or_else(|| v.get("message")))
        .and_then(Value::as_str)
        .map(str::to_string)
        .unwrap_or_else(|| body.trim().chars().take(300).collect());
    if detail.is_empty() {
        format!("Server akun menolak permintaan ({status}).")
    } else {
        detail
    }
}

async fn post_json(state: &AppState, path: &str, body: Value) -> AppResult<Value> {
    let response = state
        .http
        .post(format!("{}{path}", server_url(state)?))
        .timeout(REQUEST_TIMEOUT)
        .json(&body)
        .send()
        .await?;
    let status = response.status();
    let text = response.text().await?;
    if !status.is_success() {
        return Err(AppError::Invalid(error_detail(status, &text)));
    }
    Ok(serde_json::from_str(&text)?)
}

fn store_session(state: &AppState, data: &Value) -> AppResult<Value> {
    let token = data
        .get("token")
        .or_else(|| data.get("access_token"))
        .and_then(Value::as_str)
        .filter(|t| !t.is_empty())
        .ok_or_else(|| AppError::msg("Server akun tidak mengirim token sesi."))?;
    let user = data.get("user").cloned().unwrap_or(Value::Null);
    state.secrets.set(TOKEN_KEY, token)?;
    state.db.set_setting(USER_KEY, &cached_profile(&user))?;
    Ok(json!({ "ok": true, "user": public_user(&user) }))
}

fn clear_session(state: &AppState) -> AppResult<()> {
    state.secrets.delete(TOKEN_KEY)?;
    state.db.delete_setting(USER_KEY)
}

/// Account id of the signed-in user (from the cached profile), for the install heartbeat.
pub fn signed_in_user_id(state: &AppState) -> Option<i64> {
    if !state.secrets.has(TOKEN_KEY) {
        return None;
    }
    state.db.get_setting(USER_KEY).ok().flatten().and_then(|u| u.get("id").and_then(Value::as_i64))
}

/// Cached profile in the frontend `User` shape (email is not cached).
fn offline_user(state: &AppState) -> AppResult<Value> {
    Ok(match state.db.get_setting(USER_KEY)? {
        Some(mut user) => {
            if let Value::Object(map) = &mut user {
                map.insert("email".into(), json!(""));
            }
            user
        }
        None => Value::Null,
    })
}

#[tauri::command]
pub async fn auth_login(
    state: State<'_, Arc<AppState>>,
    username_or_email: String,
    password: String,
) -> AppResult<Value> {
    let data = post_json(
        &state,
        "/api/auth/login",
        json!({ "username_or_email": username_or_email.trim(), "password": password }),
    )
    .await?;
    let out = store_session(&state, &data)?;
    crate::telemetry::nudge(state.inner().clone());
    Ok(out)
}

#[tauri::command]
pub async fn auth_register(
    state: State<'_, Arc<AppState>>,
    username: String,
    email: String,
    password: String,
) -> AppResult<Value> {
    let data = post_json(
        &state,
        "/api/auth/register",
        json!({ "username": username.trim(), "email": email.trim(), "password": password }),
    )
    .await?;
    let out = store_session(&state, &data)?;
    crate::telemetry::nudge(state.inner().clone());
    Ok(out)
}

/// `{ ok, user, offline }`. Online: refreshes the profile (and signs out a revoked session).
/// Offline or VPS unreachable: the cached profile, so local projects stay usable.
#[tauri::command]
pub async fn auth_me(state: State<'_, Arc<AppState>>) -> AppResult<Value> {
    if dev_bypass() && !state.secrets.has(TOKEN_KEY) {
        return Ok(json!({ "ok": true, "offline": true, "user": {
            "id": 0, "username": "dev", "email": "", "display_name": "Developer" } }));
    }
    let Some(token) = state.secrets.get(TOKEN_KEY)? else {
        return Ok(json!({ "ok": true, "user": null, "offline": false }));
    };
    let Ok(base) = server_url(&state) else {
        return Ok(json!({ "ok": true, "user": offline_user(&state)?, "offline": true }));
    };
    let response = state
        .http
        .get(format!("{base}/api/auth/me"))
        .bearer_auth(&token)
        .timeout(Duration::from_secs(8))
        .send()
        .await;
    let response = match response {
        Ok(r) => r,
        Err(err) => {
            log::info!("auth/me unreachable, using cached profile: {err}");
            return Ok(json!({ "ok": true, "user": offline_user(&state)?, "offline": true }));
        }
    };
    let status = response.status();
    if status == reqwest::StatusCode::UNAUTHORIZED || status == reqwest::StatusCode::FORBIDDEN {
        clear_session(&state)?;
        return Ok(json!({ "ok": true, "user": null, "offline": false }));
    }
    if !status.is_success() {
        return Ok(json!({ "ok": true, "user": offline_user(&state)?, "offline": true }));
    }
    let data: Value = response.json().await.unwrap_or(Value::Null);
    match data.get("user").filter(|u| !u.is_null()) {
        Some(user) => {
            state.db.set_setting(USER_KEY, &cached_profile(user))?;
            Ok(json!({ "ok": true, "user": public_user(user), "offline": false }))
        }
        None => {
            // The server no longer recognises this session.
            clear_session(&state)?;
            Ok(json!({ "ok": true, "user": null, "offline": false }))
        }
    }
}

#[tauri::command]
pub async fn auth_logout(state: State<'_, Arc<AppState>>) -> AppResult<Value> {
    clear_session(&state)?;
    Ok(json!({ "ok": true }))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The built-in server answers through the app's own HTTP client (read-only: no sign-in).
    /// `cargo test live_server_reachable -- --ignored`
    #[tokio::test]
    #[ignore]
    async fn live_server_reachable() {
        let state = crate::state::testing::test_state_with_server(&crate::storage::settings::server_url());
        let response = state.http.get(format!("{}/api/auth/me", server_url(&state).unwrap())).send().await.unwrap();
        assert!(response.status().is_success(), "HTTP {}", response.status());
        let body: Value = response.json().await.unwrap();
        assert_eq!(body["ok"], true);
        assert!(body["user"].is_null());
    }

    #[test]
    fn credential_token_never_reaches_the_webview() {
        let user = json!({ "id": 7, "username": "a", "email": "a@x.test", "credential_token": "secret" });
        let public = public_user(&user);
        assert!(public.get("credential_token").is_none());
        assert_eq!(public["email"], "a@x.test");
        let cached = cached_profile(&user);
        assert!(cached.get("email").is_none() && cached.get("credential_token").is_none());
        assert_eq!(cached["id"], 7);
    }

    #[test]
    fn error_detail_prefers_fastapi_detail() {
        let s = reqwest::StatusCode::UNAUTHORIZED;
        assert_eq!(error_detail(s, r#"{"detail":"Username/email atau kata sandi tidak valid."}"#),
            "Username/email atau kata sandi tidak valid.");
        assert_eq!(error_detail(s, "plain"), "plain");
        assert!(error_detail(s, "").contains("401"));
    }
}
