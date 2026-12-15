//! Buffer GraphQL client (port of `backend/app/buffer.py`).
//!
//! API keys live in the OS keychain under `buffer:<account id>`; SQLite keeps only the id, the
//! label and the key's last 4 characters (so Settings can tell accounts apart).

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use rusqlite::params;
use serde::Serialize;
use serde_json::{json, Value};

use crate::error::{AppError, AppResult};
use crate::state::AppState;

/// Services that accept video posts through Buffer.
pub const VIDEO_SERVICES: &[&str] = &[
    "instagram", "tiktok", "youtube", "facebook", "linkedin", "twitter", "threads", "bluesky", "mastodon",
    "pinterest", "googlebusiness",
];
pub const MODES: &[&str] = &["addToQueue", "shareNow", "shareNext", "customScheduled"];
/// Channel lists are cached to save quota (Buffer Free: 250 requests a day).
const CACHE_TTL: Duration = Duration::from_secs(600);
const TIMEOUT: Duration = Duration::from_secs(60);
const NO_ACCOUNT: &str =
    "Belum ada akun Buffer. Tambahkan di Pengaturan → Publikasi (API key dibuat di publish.buffer.com/settings/api).";

fn api_url() -> String {
    std::env::var("CLIPPING_STUDIO_BUFFER_API_URL").unwrap_or_else(|_| "https://api.buffer.com".into())
}

fn secret_key(account_id: &str) -> String {
    format!("buffer:{account_id}")
}

type ChannelCache = Mutex<HashMap<String, (Instant, Vec<Value>)>>;

fn cache() -> &'static ChannelCache {
    static CACHE: OnceLock<ChannelCache> = OnceLock::new();
    CACHE.get_or_init(Default::default)
}

fn clear_cache(account_id: Option<&str>) {
    let mut map = cache().lock().unwrap_or_else(|p| p.into_inner());
    match account_id {
        Some(id) => {
            map.remove(id);
        }
        None => map.clear(),
    }
}

// ---------- accounts ----------

#[derive(Debug, Clone, Serialize)]
pub struct Account {
    pub id: String,
    pub label: String,
    pub key_hint: String,
}

pub fn accounts(state: &AppState) -> AppResult<Vec<Account>> {
    state.db.with(|c| {
        let mut stmt = c.prepare("SELECT id, label, key_hint FROM buffer_accounts ORDER BY created_at, id")?;
        let rows = stmt.query_map([], |r| Ok(Account { id: r.get(0)?, label: r.get(1)?, key_hint: r.get(2)? }))?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    })
}

pub fn account(state: &AppState, account_id: &str) -> AppResult<Account> {
    accounts(state)?
        .into_iter()
        .find(|a| a.id == account_id)
        .ok_or_else(|| AppError::NotFound("Akun Buffer tidak ditemukan.".into()))
}

fn api_key(state: &AppState, account_id: &str) -> AppResult<String> {
    state.secrets.get(&secret_key(account_id))?.ok_or_else(|| {
        AppError::Invalid("API key akun Buffer ini hilang dari keychain. Hapus akunnya lalu tambahkan lagi.".into())
    })
}

fn key_hint(api_key: &str) -> String {
    let tail: String = api_key.chars().rev().take(4).collect::<Vec<_>>().into_iter().rev().collect();
    format!("…{tail}")
}

/// Checks the key against Buffer (and reads the organisation name) before storing it.
pub async fn add_account(state: &AppState, label: &str, api_key: &str) -> AppResult<Value> {
    let api_key = api_key.trim();
    if api_key.is_empty() {
        return Err(AppError::Invalid("API key kosong.".into()));
    }
    for existing in accounts(state)? {
        if state.secrets.get(&secret_key(&existing.id))?.as_deref() == Some(api_key) {
            return Err(AppError::Conflict(format!("API key ini sudah terdaftar sebagai “{}”.", existing.label)));
        }
    }
    let data = graphql(state, api_key, "query { account { organizations { id name } } }", json!({})).await?;
    let orgs: Vec<String> = data["account"]["organizations"]
        .as_array()
        .map(|a| a.iter().filter_map(|o| o["name"].as_str().map(str::to_string)).collect())
        .unwrap_or_default();
    let label = match label.trim() {
        "" => orgs.first().cloned().unwrap_or_else(|| "Akun Buffer".into()),
        l => l.chars().take(60).collect(),
    };
    let id = uuid::Uuid::new_v4().simple().to_string()[..8].to_string();
    state.secrets.set(&secret_key(&id), api_key)?;
    let saved = state.db.with(|c| {
        c.execute(
            "INSERT INTO buffer_accounts (id, label, created_at, key_hint) VALUES (?1, ?2, ?3, ?4)",
            params![id, label, chrono::Utc::now().timestamp(), key_hint(api_key)],
        )?;
        Ok(())
    });
    if let Err(err) = saved {
        let _ = state.secrets.delete(&secret_key(&id));
        return Err(err);
    }
    clear_cache(None);
    Ok(json!({ "id": id, "label": label, "organizations": orgs }))
}

pub fn rename_account(state: &AppState, account_id: &str, label: &str) -> AppResult<()> {
    let label: String = label.trim().chars().take(60).collect();
    if label.is_empty() {
        return Err(AppError::Invalid("Nama akun tidak boleh kosong.".into()));
    }
    let changed =
        state.db.with(|c| Ok(c.execute("UPDATE buffer_accounts SET label=?1 WHERE id=?2", params![label, account_id])?))?;
    if changed == 0 {
        return Err(AppError::NotFound("Akun Buffer tidak ditemukan.".into()));
    }
    clear_cache(Some(account_id));
    Ok(())
}

pub fn remove_account(state: &AppState, account_id: &str) -> AppResult<()> {
    account(state, account_id)?;
    state.secrets.delete(&secret_key(account_id))?;
    state.db.with(|c| Ok(c.execute("DELETE FROM buffer_accounts WHERE id=?1", params![account_id])?))?;
    clear_cache(Some(account_id));
    Ok(())
}

// ---------- API ----------

/// Turns a Buffer HTTP response into data or a readable error.
fn parse_response(status: u16, retry_after: Option<&str>, body: &str) -> AppResult<Value> {
    match status {
        429 => {
            return Err(AppError::Invalid(format!(
                "Batas request Buffer tercapai. Coba lagi dalam {} detik.",
                retry_after.unwrap_or("?")
            )))
        }
        401 => return Err(AppError::Invalid("API key Buffer tidak valid.".into())),
        _ => {}
    }
    let body: Value = serde_json::from_str(body)
        .map_err(|_| AppError::Invalid(format!("Respons Buffer tidak terbaca (HTTP {status}).")))?;
    if let Some(err) = body["errors"].as_array().and_then(|e| e.first()) {
        let message = err["message"].as_str().unwrap_or("error");
        let code = err["extensions"]["code"].as_str().unwrap_or("");
        return Err(AppError::Invalid(if code.is_empty() {
            format!("Buffer: {message}")
        } else {
            format!("Buffer: {message} ({code})")
        }));
    }
    Ok(match body.get("data") {
        Some(Value::Null) | None => json!({}),
        Some(data) => data.clone(),
    })
}

pub async fn graphql(state: &AppState, key: &str, query: &str, variables: Value) -> AppResult<Value> {
    let response = state
        .http
        .post(api_url())
        .timeout(TIMEOUT)
        .bearer_auth(key)
        .json(&json!({ "query": query, "variables": variables }))
        .send()
        .await
        .map_err(|e| AppError::Invalid(format!("Tidak bisa terhubung ke Buffer: {e}")))?;
    let status = response.status().as_u16();
    let retry_after = response.headers().get("retry-after").and_then(|v| v.to_str().ok()).map(str::to_string);
    let body = response.text().await?;
    parse_response(status, retry_after.as_deref(), &body)
}

/// Adds the fields the UI and `publish` rely on to a raw Buffer channel.
fn decorate_channel(mut channel: Value, org: &str, account: &Account) -> Value {
    let service = channel["service"].as_str().unwrap_or("").to_string();
    let id = channel["id"].as_str().unwrap_or("").to_string();
    if let Value::Object(map) = &mut channel {
        map.insert("organization".into(), json!(org));
        map.insert("supportsVideo".into(), json!(VIDEO_SERVICES.contains(&service.as_str())));
        map.insert("account_id".into(), json!(account.id));
        map.insert("account".into(), json!(account.label));
        // Unique across accounts.
        map.insert("key".into(), json!(format!("{}:{id}", account.id)));
    }
    channel
}

pub async fn account_channels(state: &AppState, account: &Account, refresh: bool) -> AppResult<Vec<Value>> {
    if !refresh {
        let map = cache().lock().unwrap_or_else(|p| p.into_inner());
        if let Some((at, channels)) = map.get(&account.id) {
            if at.elapsed() < CACHE_TTL {
                return Ok(channels.clone());
            }
        }
    }
    let key = api_key(state, &account.id)?;
    let orgs = graphql(state, &key, "query { account { organizations { id name } } }", json!({})).await?;
    let mut channels = Vec::new();
    for org in orgs["account"]["organizations"].as_array().cloned().unwrap_or_default() {
        let data = graphql(
            state,
            &key,
            "query Channels($input: ChannelsInput!) {
              channels(input: $input) { id name displayName service avatar isDisconnected isLocked }
            }",
            json!({ "input": { "organizationId": org["id"] } }),
        )
        .await?;
        let org_name = org["name"].as_str().unwrap_or("");
        for channel in data["channels"].as_array().cloned().unwrap_or_default() {
            channels.push(decorate_channel(channel, org_name, account));
        }
    }
    cache().lock().unwrap_or_else(|p| p.into_inner()).insert(account.id.clone(), (Instant::now(), channels.clone()));
    Ok(channels)
}

/// Channels of one account or of all accounts. A failing account (revoked key, quota) does not
/// hide the others; its problem comes back separately as a warning.
pub async fn channels_and_errors(
    state: &AppState,
    refresh: bool,
    account_id: Option<&str>,
) -> AppResult<(Vec<Value>, Vec<String>)> {
    let targets = match account_id {
        Some(id) => vec![account(state, id)?],
        None => accounts(state)?,
    };
    if targets.is_empty() {
        return Err(AppError::Invalid(NO_ACCOUNT.into()));
    }
    let (mut channels, mut errors) = (Vec::new(), Vec::new());
    for acc in &targets {
        match account_channels(state, acc, refresh).await {
            Ok(found) => channels.extend(found),
            Err(err) => errors.push(format!("{}: {err}", acc.label)),
        }
    }
    if channels.is_empty() && !errors.is_empty() {
        return Err(AppError::Invalid(errors.join(" | ")));
    }
    Ok((channels, errors))
}

/// Per-service metadata so the video goes out as a short-form post.
pub fn metadata(service: &str, title: &str) -> Option<Value> {
    match service {
        "instagram" => Some(json!({ "instagram": { "type": "reel", "shouldShareToFeed": true } })),
        "facebook" => Some(json!({ "facebook": { "type": "reel" } })),
        "youtube" => Some(json!({
            "youtube": { "title": title.chars().take(100).collect::<String>(), "categoryId": "22", "privacy": "public" }
        })),
        _ => None,
    }
}

const CREATE_POST: &str = "mutation CreatePost($input: CreatePostInput!) {
  createPost(input: $input) {
    __typename
    ... on PostActionSuccess { post { id status dueAt externalLink } }
    ... on MutationError { message }
  }
}";

pub fn post_input(
    channel: &Value,
    text: &str,
    video_url: &str,
    title: &str,
    mode: &str,
    due_at: Option<&str>,
) -> AppResult<Value> {
    if !MODES.contains(&mode) {
        return Err(AppError::Invalid(format!("Mode posting tidak dikenal: {mode}")));
    }
    let mut input = json!({
        "channelId": channel["id"],
        "text": text,
        "schedulingType": "automatic",
        "mode": mode,
        "needsApproval": false,
        "assets": [{ "video": { "url": video_url, "metadata": { "thumbnailOffset": 1000 } } }],
        "source": "clipping-studio",
    });
    if mode == "customScheduled" {
        let due = due_at.filter(|d| !d.is_empty()).ok_or_else(|| AppError::Invalid("Waktu jadwal belum diisi.".into()))?;
        input["dueAt"] = json!(due);
    }
    if let Some(meta) = metadata(channel["service"].as_str().unwrap_or(""), title) {
        input["metadata"] = meta;
    }
    Ok(input)
}

pub async fn create_video_post(
    state: &AppState,
    channel: &Value,
    text: &str,
    video_url: &str,
    title: &str,
    mode: &str,
    due_at: Option<&str>,
) -> AppResult<Value> {
    let account_id = channel["account_id"].as_str().unwrap_or("");
    let key = api_key(state, account_id)?;
    let input = post_input(channel, text, video_url, title, mode, due_at)?;
    let data = graphql(state, &key, CREATE_POST, json!({ "input": input })).await?;
    let result = &data["createPost"];
    match result.get("post") {
        Some(post) if !post.is_null() => Ok(post.clone()),
        _ => Err(AppError::Invalid(result["message"].as_str().map(str::to_string).unwrap_or_else(|| {
            format!("Buffer menolak post ({}).", result["__typename"].as_str().unwrap_or("unknown"))
        }))),
    }
}

/// One aliased query for up to 30 posts.
pub fn statuses_query(post_ids: &[String]) -> (String, Value) {
    let ids = &post_ids[..post_ids.len().min(30)];
    let fields = "id status dueAt sentAt externalLink error { message }";
    let params: Vec<String> = (0..ids.len()).map(|i| format!("$id{i}: PostId!")).collect();
    let body: Vec<String> =
        (0..ids.len()).map(|i| format!("  p{i}: post(input: {{ id: $id{i} }}) {{ {fields} }}")).collect();
    let variables: serde_json::Map<String, Value> =
        ids.iter().enumerate().map(|(i, id)| (format!("id{i}"), json!(id))).collect();
    (format!("query PostStatuses({}) {{\n{}\n}}", params.join(", "), body.join("\n")), Value::Object(variables))
}

pub async fn post_statuses(state: &AppState, account_id: &str, post_ids: &[String]) -> AppResult<HashMap<String, Value>> {
    if post_ids.is_empty() {
        return Ok(HashMap::new());
    }
    let key = api_key(state, account_id)?;
    let (query, variables) = statuses_query(post_ids);
    let data = graphql(state, &key, &query, variables).await?;
    Ok(data
        .as_object()
        .map(|m| {
            m.values()
                .filter_map(|v| v["id"].as_str().map(|id| (id.to_string(), v.clone())))
                .collect()
        })
        .unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_buffer_errors() {
        let e = parse_response(429, Some("30"), "").unwrap_err().to_string();
        assert!(e.contains("30 detik"));
        assert_eq!(parse_response(401, None, "").unwrap_err().to_string(), "API key Buffer tidak valid.");
        let body = r#"{"errors":[{"message":"Not allowed","extensions":{"code":"FORBIDDEN"}}]}"#;
        assert_eq!(parse_response(200, None, body).unwrap_err().to_string(), "Buffer: Not allowed (FORBIDDEN)");
        assert!(parse_response(502, None, "<html>").unwrap_err().to_string().contains("HTTP 502"));
        assert_eq!(parse_response(200, None, r#"{"data":{"a":1}}"#).unwrap(), json!({"a":1}));
        assert_eq!(parse_response(200, None, r#"{"data":null}"#).unwrap(), json!({}));
    }

    #[test]
    fn decorates_channels_and_hints_keys() {
        let acc = Account { id: "a1".into(), label: "Kantor".into(), key_hint: String::new() };
        let ch = decorate_channel(json!({"id": "c9", "service": "tiktok"}), "Org", &acc);
        assert_eq!(ch["key"], "a1:c9");
        assert_eq!(ch["supportsVideo"], true);
        assert_eq!(ch["account"], "Kantor");
        let ch = decorate_channel(json!({"id": "c1", "service": "startpage"}), "Org", &acc);
        assert_eq!(ch["supportsVideo"], false);
        assert_eq!(key_hint("abcdef123"), "…f123");
        assert_eq!(key_hint("ab"), "…ab");
    }

    #[test]
    fn builds_post_input_like_the_web() {
        let ch = json!({"id": "c1", "service": "youtube"});
        let title = "x".repeat(150);
        let input = post_input(&ch, "teks", "https://cdn/v.mp4", &title, "addToQueue", None).unwrap();
        assert_eq!(input["channelId"], "c1");
        assert_eq!(input["assets"][0]["video"]["url"], "https://cdn/v.mp4");
        assert_eq!(input["metadata"]["youtube"]["title"].as_str().unwrap().len(), 100);
        assert!(input.get("dueAt").is_none());

        let ig = json!({"id": "c2", "service": "instagram"});
        let input = post_input(&ig, "t", "u", "T", "customScheduled", Some("2030-01-01T00:00:00Z")).unwrap();
        assert_eq!(input["dueAt"], "2030-01-01T00:00:00Z");
        assert_eq!(input["metadata"]["instagram"]["type"], "reel");
        assert!(post_input(&ig, "t", "u", "T", "customScheduled", None).is_err());
        assert!(post_input(&ig, "t", "u", "T", "later", None).is_err());
        assert!(post_input(&json!({"id": "c3", "service": "tiktok"}), "t", "u", "T", "shareNow", None).unwrap().get("metadata").is_none());
    }

    #[test]
    fn aliases_status_queries() {
        let ids: Vec<String> = (0..35).map(|i| format!("p{i}")).collect();
        let (query, vars) = statuses_query(&ids);
        assert!(query.starts_with("query PostStatuses($id0: PostId!, $id1: PostId!"));
        assert!(query.contains("p29: post(input: { id: $id29 })"));
        assert!(!query.contains("$id30"));
        assert_eq!(vars["id29"], "p29");
        assert_eq!(vars.as_object().unwrap().len(), 30);
    }
}
