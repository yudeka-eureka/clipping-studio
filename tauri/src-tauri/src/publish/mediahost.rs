//! Public HTTPS hosting for clips (Buffer's API takes a video URL, not a file upload).
//! Port of `backend/app/mediahost.py` for the user's own Cloudinary or Cloudflare R2 account.
//! The desktop app has no "server default" host: there is no server-side storage to fall back on.
//!
//! Credentials are one JSON object per provider in the OS keychain (`mediahost:<provider>`).
//! The UI only ever gets the non-secret fields back.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use hmac::{Hmac, Mac};
use serde_json::{json, Value};
use sha1::Sha1;
use sha2::{Digest, Sha256};
use tokio::io::AsyncReadExt;
use tokio_util::sync::CancellationToken;

use crate::error::{AppError, AppResult};
use crate::state::AppState;

pub type Creds = BTreeMap<String, String>;
pub type Progress<'a> = &'a (dyn Fn(f64) + Send + Sync);

pub const PROVIDERS: &[&str] = &["cloudinary", "r2"];
const CLOUDINARY_FIELDS: &[&str] = &["cloud_name", "api_key", "api_secret"];
const R2_FIELDS: &[&str] = &["account_id", "access_key_id", "secret_access_key", "bucket", "public_url"];
const SECRET_FIELDS: &[&str] = &["api_secret", "secret_access_key"];
/// Cloudinary chunk size (every chunk but the last must be at least 5 MB).
const CHUNK: usize = 20 * 1024 * 1024;
const UPLOAD_TIMEOUT: Duration = Duration::from_secs(30 * 60);
const CHECK_TIMEOUT: Duration = Duration::from_secs(20);
const EMPTY_SHA256: &str = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";

pub fn fields(provider: &str) -> AppResult<&'static [&'static str]> {
    match provider {
        "cloudinary" => Ok(CLOUDINARY_FIELDS),
        "r2" => Ok(R2_FIELDS),
        _ => Err(AppError::Invalid(format!("Penyedia hosting '{provider}' tidak didukung."))),
    }
}

fn label(field: &str) -> &'static str {
    match field {
        "cloud_name" => "Cloud name",
        "api_key" => "API key",
        "api_secret" => "API secret",
        "account_id" => "Account ID",
        "access_key_id" => "Access key ID",
        "secret_access_key" => "Secret access key",
        "bucket" => "Bucket",
        "public_url" => "URL publik bucket",
        _ => "?",
    }
}

pub fn provider_name(provider: &str) -> &'static str {
    match provider {
        "cloudinary" => "Cloudinary",
        "r2" => "Cloudflare R2",
        _ => "hosting video",
    }
}

fn secret_key(provider: &str) -> String {
    format!("mediahost:{provider}")
}

// ---------- credentials ----------

pub fn load(state: &AppState, provider: &str) -> AppResult<Creds> {
    fields(provider)?;
    Ok(match state.secrets.get(&secret_key(provider))? {
        Some(raw) => serde_json::from_str(&raw).unwrap_or_default(),
        None => Creds::new(),
    })
}

pub fn missing(provider: &str, creds: &Creds) -> AppResult<Vec<&'static str>> {
    Ok(fields(provider)?
        .iter()
        .filter(|f| creds.get(**f).map(|v| v.trim().is_empty()).unwrap_or(true))
        .map(|f| label(f))
        .collect())
}

/// Merges `incoming` into the stored credentials: a blank secret keeps the stored one (the UI
/// never sees secrets, so it sends them only when they change). Makes `provider` the active host.
pub fn save(state: &AppState, provider: &str, incoming: &Creds) -> AppResult<()> {
    let mut creds = load(state, provider)?;
    for field in fields(provider)? {
        let value = incoming.get(*field).map(|v| v.trim().to_string()).unwrap_or_default();
        if SECRET_FIELDS.contains(field) && value.is_empty() {
            continue;
        }
        creds.insert(field.to_string(), value);
    }
    if let Some(url) = creds.get_mut("public_url") {
        *url = url.trim_end_matches('/').to_string();
        if !url.starts_with("https://") {
            return Err(AppError::Invalid("URL publik bucket harus diawali https://".into()));
        }
    }
    let lacking = missing(provider, &creds)?;
    if !lacking.is_empty() {
        return Err(AppError::Invalid(format!(
            "Kredensial {} belum lengkap: {}.",
            provider_name(provider),
            lacking.join(", ")
        )));
    }
    state.secrets.set(&secret_key(provider), &serde_json::to_string(&creds)?)?;
    state.settings()?.patched(&json!({ "media_host": provider }))?.save(&state.db)
}

pub fn remove(state: &AppState, provider: &str) -> AppResult<()> {
    fields(provider)?;
    state.secrets.delete(&secret_key(provider))?;
    let settings = state.settings()?;
    if settings.media_host == provider {
        settings.patched(&json!({ "media_host": "" }))?.save(&state.db)?;
    }
    Ok(())
}

/// What Settings shows: the active provider and each provider's non-secret fields.
pub fn public_view(state: &AppState) -> AppResult<Value> {
    let mut out = json!({ "provider": state.settings()?.media_host });
    for provider in PROVIDERS {
        let creds = load(state, provider)?;
        let mut view = serde_json::Map::new();
        for field in fields(provider)? {
            let value = creds.get(*field).cloned().unwrap_or_default();
            if SECRET_FIELDS.contains(field) {
                view.insert(format!("has_{field}"), json!(!value.is_empty()));
            } else {
                view.insert(field.to_string(), json!(value));
            }
        }
        view.insert("configured".into(), json!(missing(provider, &creds)?.is_empty()));
        out[*provider] = Value::Object(view);
    }
    Ok(out)
}

/// The active provider and its complete credentials, or an error telling the user what to set up.
pub fn active(state: &AppState) -> AppResult<(String, Creds)> {
    let provider = state.settings()?.media_host;
    if provider.is_empty() {
        return Err(AppError::Invalid(
            "Hosting video belum diatur. Buffer butuh link video publik: hubungkan Cloudinary atau \
             Cloudflare R2 di Pengaturan → Publikasi."
                .into(),
        ));
    }
    let creds = load(state, &provider)?;
    let lacking = missing(&provider, &creds)?;
    if !lacking.is_empty() {
        return Err(AppError::Invalid(format!(
            "Kredensial {} belum lengkap ({}). Buka Pengaturan → Publikasi.",
            provider_name(&provider),
            lacking.join(", ")
        )));
    }
    Ok((provider, creds))
}

fn get<'a>(creds: &'a Creds, field: &str) -> &'a str {
    creds.get(field).map(|s| s.trim()).unwrap_or("")
}

// ---------- signing ----------

pub fn cloudinary_signature(params: &BTreeMap<&str, String>, secret: &str) -> String {
    let to_sign = params.iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join("&");
    hex::encode(Sha1::digest(format!("{to_sign}{secret}").as_bytes()))
}

fn hmac(key: &[u8], data: &str) -> Vec<u8> {
    let mut mac = Hmac::<Sha256>::new_from_slice(key).expect("HMAC takes any key length");
    mac.update(data.as_bytes());
    mac.finalize().into_bytes().to_vec()
}

/// S3 URI encoding of one path segment (RFC 3986 unreserved characters stay as they are).
fn uri_encode(segment: &str) -> String {
    segment
        .bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

fn encode_path(path: &str) -> String {
    path.split('/').map(uri_encode).collect::<Vec<_>>().join("/")
}

pub struct SigV4<'a> {
    pub access_key: &'a str,
    pub secret_key: &'a str,
    pub region: &'a str,
    pub service: &'a str,
}

impl SigV4<'_> {
    /// `Authorization` header for a request. `headers` are (lowercase name, value) and must
    /// include `host`, `x-amz-date` and `x-amz-content-sha256`; `amz_date` is `YYYYMMDDTHHMMSSZ`.
    pub fn authorization(
        &self,
        method: &str,
        canonical_uri: &str,
        headers: &[(&str, String)],
        payload_hash: &str,
        amz_date: &str,
    ) -> String {
        let mut sorted: Vec<(String, String)> =
            headers.iter().map(|(k, v)| (k.to_ascii_lowercase(), v.trim().to_string())).collect();
        sorted.sort();
        let canonical_headers: String = sorted.iter().map(|(k, v)| format!("{k}:{v}\n")).collect();
        let signed_headers = sorted.iter().map(|(k, _)| k.as_str()).collect::<Vec<_>>().join(";");
        let canonical_request =
            format!("{method}\n{canonical_uri}\n\n{canonical_headers}\n{signed_headers}\n{payload_hash}");
        let date = &amz_date[..8];
        let scope = format!("{date}/{}/{}/aws4_request", self.region, self.service);
        let string_to_sign = format!(
            "AWS4-HMAC-SHA256\n{amz_date}\n{scope}\n{}",
            hex::encode(Sha256::digest(canonical_request.as_bytes()))
        );
        let mut key = hmac(format!("AWS4{}", self.secret_key).as_bytes(), date);
        for part in [self.region, self.service, "aws4_request"] {
            key = hmac(&key, part);
        }
        let signature = hex::encode(hmac(&key, &string_to_sign));
        format!(
            "AWS4-HMAC-SHA256 Credential={}/{scope}, SignedHeaders={signed_headers}, Signature={signature}",
            self.access_key
        )
    }
}

struct R2<'a> {
    /// `https://<host>` (a local server in tests).
    base: String,
    host: String,
    bucket: &'a str,
    signer: SigV4<'a>,
}

impl<'a> R2<'a> {
    fn new(creds: &'a Creds) -> R2<'a> {
        let host = format!("{}.r2.cloudflarestorage.com", get(creds, "account_id"));
        R2 {
            base: format!("https://{host}"),
            host,
            bucket: get(creds, "bucket"),
            signer: SigV4 {
                access_key: get(creds, "access_key_id"),
                secret_key: get(creds, "secret_access_key"),
                region: "auto",
                service: "s3",
            },
        }
    }

    /// Signed request for `/<bucket>[/<key>]`.
    fn request(
        &self,
        http: &reqwest::Client,
        method: reqwest::Method,
        key: Option<&str>,
        payload_hash: &str,
        content_type: Option<&str>,
    ) -> reqwest::RequestBuilder {
        let uri = match key {
            Some(k) => format!("/{}/{}", uri_encode(self.bucket), encode_path(k)),
            None => format!("/{}", uri_encode(self.bucket)),
        };
        let amz_date = chrono::Utc::now().format("%Y%m%dT%H%M%SZ").to_string();
        let mut headers = vec![
            ("host", self.host.clone()),
            ("x-amz-content-sha256", payload_hash.to_string()),
            ("x-amz-date", amz_date.clone()),
        ];
        if let Some(ct) = content_type {
            headers.push(("content-type", ct.to_string()));
        }
        let auth = self.signer.authorization(method.as_str(), &uri, &headers, payload_hash, &amz_date);
        let mut req = http
            .request(method, format!("{}{uri}", self.base))
            .header("x-amz-content-sha256", payload_hash)
            .header("x-amz-date", amz_date)
            .header("authorization", auth);
        if let Some(ct) = content_type {
            req = req.header("content-type", ct);
        }
        req
    }
}

/// `<Code>`/`<Message>` from an S3 error body.
fn s3_error(status: u16, body: &str) -> String {
    let tag = |name: &str| {
        let open = format!("<{name}>");
        let start = body.find(&open)? + open.len();
        let end = body[start..].find(&format!("</{name}>"))? + start;
        Some(body[start..end].to_string())
    };
    match (tag("Code"), tag("Message")) {
        (Some(code), Some(msg)) => format!("{code}: {msg}"),
        (Some(code), None) => code,
        _ => format!("HTTP {status}"),
    }
}

// ---------- check ----------

/// Tests the credentials without uploading anything.
pub async fn check(http: &reqwest::Client, provider: &str, creds: &Creds) -> AppResult<String> {
    let lacking = missing(provider, creds)?;
    if !lacking.is_empty() {
        return Err(AppError::Invalid(format!(
            "Kredensial {} belum lengkap: {}.",
            provider_name(provider),
            lacking.join(", ")
        )));
    }
    match provider {
        "cloudinary" => {
            let cloud = get(creds, "cloud_name");
            let resp = http
                .get(format!("https://api.cloudinary.com/v1_1/{cloud}/ping"))
                .basic_auth(get(creds, "api_key"), Some(get(creds, "api_secret")))
                .timeout(CHECK_TIMEOUT)
                .send()
                .await
                .map_err(|e| AppError::Invalid(format!("Tidak bisa terhubung ke Cloudinary: {e}")))?;
            let status = resp.status().as_u16();
            if status == 200 {
                return Ok(format!("Terhubung ke Cloudinary (cloud “{cloud}”)."));
            }
            let body = resp.text().await.unwrap_or_default();
            let hint = if status == 401 {
                "cloud name, API key, atau API secret salah".to_string()
            } else {
                body.chars().take(120).collect()
            };
            Err(AppError::Invalid(format!("Cloudinary menolak (HTTP {status}): {hint}")))
        }
        _ => {
            let r2 = R2::new(creds);
            let resp = r2
                .request(http, reqwest::Method::HEAD, None, EMPTY_SHA256, None)
                .timeout(CHECK_TIMEOUT)
                .send()
                .await
                .map_err(|e| AppError::Invalid(format!("Tidak bisa terhubung ke Cloudflare R2: {e}")))?;
            match resp.status().as_u16() {
                200 => Ok(format!("Terhubung ke Cloudflare R2 (bucket “{}”).", r2.bucket)),
                403 => Err(AppError::Invalid(
                    "Cloudflare R2 menolak: access key salah atau tidak punya izin ke bucket ini.".into(),
                )),
                404 => Err(AppError::Invalid(format!("Bucket “{}” tidak ditemukan di akun R2 ini.", r2.bucket))),
                status => Err(AppError::Invalid(format!("Cloudflare R2 menolak (HTTP {status})."))),
            }
        }
    }
}

// ---------- upload ----------

async fn read_chunk(file: &mut tokio::fs::File, max: usize) -> std::io::Result<Vec<u8>> {
    let mut buf = Vec::with_capacity(max.min(1 << 20));
    file.take(max as u64).read_to_end(&mut buf).await?;
    Ok(buf)
}

async fn upload_cloudinary(
    http: &reqwest::Client,
    creds: &Creds,
    path: &Path,
    key: &str,
    on_progress: Progress<'_>,
    cancel: &CancellationToken,
) -> AppResult<String> {
    let mut params = BTreeMap::new();
    params.insert("folder", "clipping-studio".to_string());
    params.insert("public_id", key.to_string());
    params.insert("timestamp", chrono::Utc::now().timestamp().to_string());
    let signature = cloudinary_signature(&params, get(creds, "api_secret"));
    let url = format!("https://api.cloudinary.com/v1_1/{}/video/upload", get(creds, "cloud_name"));
    let mut fields: Vec<(String, String)> = params.iter().map(|(k, v)| (k.to_string(), v.clone())).collect();
    fields.push(("api_key".into(), get(creds, "api_key").to_string()));
    fields.push(("signature".into(), signature));
    upload_cloudinary_to(http, &url, &fields, path, on_progress, cancel).await
}

/// Chunked upload (`X-Unique-Upload-Id` + `Content-Range`); `fields` are the signed form fields.
async fn upload_cloudinary_to(
    http: &reqwest::Client,
    url: &str,
    fields: &[(String, String)],
    path: &Path,
    on_progress: Progress<'_>,
    cancel: &CancellationToken,
) -> AppResult<String> {
    let size = tokio::fs::metadata(path).await?.len();
    let upload_id = uuid::Uuid::new_v4().simple().to_string();
    let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "clip.mp4".into());
    let mut file = tokio::fs::File::open(path).await?;
    let mut offset = 0u64;
    let mut result = Value::Null;
    while offset < size {
        let chunk = read_chunk(&mut file, CHUNK).await?;
        if chunk.is_empty() {
            break;
        }
        let end = offset + chunk.len() as u64 - 1;
        let mut form = reqwest::multipart::Form::new();
        for (k, v) in fields {
            form = form.text(k.clone(), v.clone());
        }
        let part = reqwest::multipart::Part::bytes(chunk).file_name(name.clone()).mime_str("video/mp4")?;
        let send = http
            .post(url)
            .header("X-Unique-Upload-Id", &upload_id)
            .header("Content-Range", format!("bytes {offset}-{end}/{size}"))
            .multipart(form.part("file", part))
            .timeout(UPLOAD_TIMEOUT)
            .send();
        let resp = tokio::select! {
            r = send => r.map_err(|e| AppError::Invalid(format!("Upload ke Cloudinary terputus: {e}")))?,
            _ = cancel.cancelled() => return Err(AppError::Cancelled),
        };
        let status = resp.status().as_u16();
        let body = resp.text().await.unwrap_or_default();
        let parsed: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
        if status >= 400 {
            let msg = parsed["error"]["message"].as_str().map(str::to_string).unwrap_or_else(|| format!("HTTP {status}"));
            return Err(AppError::Invalid(format!("Cloudinary menolak upload: {msg}")));
        }
        result = parsed;
        offset = end + 1;
        on_progress(offset as f64 / size as f64);
    }
    result["secure_url"]
        .as_str()
        .map(str::to_string)
        .ok_or_else(|| AppError::Invalid("Cloudinary tidak mengembalikan URL video.".into()))
}

async fn sha256_file(path: &Path) -> AppResult<String> {
    let path = path.to_path_buf();
    tokio::task::spawn_blocking(move || -> AppResult<String> {
        let mut file = std::fs::File::open(path)?;
        let mut hasher = Sha256::new();
        std::io::copy(&mut file, &mut hasher)?;
        Ok(hex::encode(hasher.finalize()))
    })
    .await
    .map_err(|e| AppError::msg(e.to_string()))?
}

async fn upload_r2(
    http: &reqwest::Client,
    creds: &Creds,
    path: &Path,
    key: &str,
    on_progress: Progress<'_>,
    cancel: &CancellationToken,
) -> AppResult<String> {
    let r2 = R2::new(creds);
    let object_key = format!("clipping-studio/{key}.mp4");
    put_object(http, &r2, &object_key, path, on_progress, cancel).await?;
    Ok(format!("{}/{object_key}", get(creds, "public_url").trim_end_matches('/')))
}

/// Streams the file with an explicit Content-Length (S3 rejects chunked uploads).
async fn put_object(
    http: &reqwest::Client,
    r2: &R2<'_>,
    object_key: &str,
    path: &Path,
    on_progress: Progress<'_>,
    cancel: &CancellationToken,
) -> AppResult<()> {
    let size = tokio::fs::metadata(path).await?.len();
    let payload_hash = sha256_file(path).await?;
    let sent = Arc::new(AtomicU64::new(0));
    let counter = sent.clone();
    let file = tokio::fs::File::open(path).await?;
    let stream = futures_util::stream::unfold(file, move |mut file| {
        let counter = counter.clone();
        async move {
            match read_chunk(&mut file, 256 * 1024).await {
                Ok(buf) if buf.is_empty() => None,
                Ok(buf) => {
                    counter.fetch_add(buf.len() as u64, Ordering::Relaxed);
                    Some((Ok::<_, std::io::Error>(buf), file))
                }
                Err(err) => Some((Err(err), file)),
            }
        }
    });
    let send = r2
        .request(http, reqwest::Method::PUT, Some(object_key), &payload_hash, Some("video/mp4"))
        .header(reqwest::header::CONTENT_LENGTH, size)
        .body(reqwest::Body::wrap_stream(stream))
        .timeout(UPLOAD_TIMEOUT)
        .send();
    tokio::pin!(send);
    let mut tick = tokio::time::interval(Duration::from_millis(500));
    let resp = loop {
        tokio::select! {
            r = &mut send => break r.map_err(|e| AppError::Invalid(format!("Upload ke Cloudflare R2 terputus: {e}")))?,
            _ = tick.tick() => on_progress(sent.load(Ordering::Relaxed) as f64 / size.max(1) as f64),
            _ = cancel.cancelled() => return Err(AppError::Cancelled),
        }
    };
    let status = resp.status().as_u16();
    if !(200..300).contains(&status) {
        let body = resp.text().await.unwrap_or_default();
        return Err(AppError::Invalid(format!("Cloudflare R2 menolak upload: {}", s3_error(status, &body))));
    }
    on_progress(1.0);
    Ok(())
}

/// Uploads the clip and returns a public HTTPS URL that answers 200 (what Buffer will fetch).
pub async fn upload(
    http: &reqwest::Client,
    provider: &str,
    creds: &Creds,
    path: &Path,
    key: &str,
    on_progress: Progress<'_>,
    cancel: &CancellationToken,
) -> AppResult<String> {
    let url = match provider {
        "cloudinary" => upload_cloudinary(http, creds, path, key, on_progress, cancel).await?,
        "r2" => upload_r2(http, creds, path, key, on_progress, cancel).await?,
        other => return Err(AppError::Invalid(format!("Penyedia hosting '{other}' tidak didukung."))),
    };
    if !url.starts_with("https://") {
        return Err(AppError::Invalid(format!("URL video harus HTTPS agar diterima Buffer: {url}")));
    }
    let head = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(30))
        .build()?
        .head(&url)
        .send()
        .await
        .map_err(|e| AppError::Invalid(format!("Video terunggah tapi URL-nya tidak bisa dibuka: {e}")))?;
    if head.status().as_u16() != 200 {
        return Err(AppError::Invalid(format!(
            "Video sudah terunggah tapi URL-nya tidak bisa diakses publik (HTTP {}): {url}. \
             Pastikan bucket punya akses publik (r2.dev atau domain sendiri).",
            head.status().as_u16()
        )));
    }
    Ok(url)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// AWS's published SigV4 example ("GET Object" in the S3 signature docs).
    #[test]
    fn sigv4_matches_the_aws_example() {
        let signer = SigV4 {
            access_key: "AKIAIOSFODNN7EXAMPLE",
            secret_key: "wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY",
            region: "us-east-1",
            service: "s3",
        };
        let auth = signer.authorization(
            "GET",
            "/test.txt",
            &[
                ("host", "examplebucket.s3.amazonaws.com".into()),
                ("range", "bytes=0-9".into()),
                ("x-amz-content-sha256", EMPTY_SHA256.into()),
                ("x-amz-date", "20130524T000000Z".into()),
            ],
            EMPTY_SHA256,
            "20130524T000000Z",
        );
        assert_eq!(
            auth,
            "AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20130524/us-east-1/s3/aws4_request, \
             SignedHeaders=host;range;x-amz-content-sha256;x-amz-date, \
             Signature=f0e8bdb87c964420e857bd35b5d6ed310bd44f0170aba48dd91039c6036bdb41"
        );
    }

    /// The R2 upload shape (path-style bucket, signed content type), checked against botocore.
    #[test]
    fn sigv4_matches_botocore_for_an_r2_put() {
        let signer = SigV4 {
            access_key: "AKIAIOSFODNN7EXAMPLE",
            secret_key: "wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY",
            region: "auto",
            service: "s3",
        };
        let uri = format!("/{}/{}", uri_encode("my-bucket"), encode_path("clipping-studio/a b.mp4"));
        // botocore signs the real body hash (empty body here).
        let hash = EMPTY_SHA256.to_string();
        let auth = signer.authorization(
            "PUT",
            &uri,
            &[
                ("host", "acc123.r2.cloudflarestorage.com".into()),
                ("x-amz-content-sha256", hash.clone()),
                ("x-amz-date", "20130524T000000Z".into()),
                ("content-type", "video/mp4".into()),
            ],
            &hash,
            "20130524T000000Z",
        );
        assert!(auth.ends_with(
            "SignedHeaders=content-type;host;x-amz-content-sha256;x-amz-date, \
             Signature=dca9b97acd127c2c5aa05f629d33dd95e8e041ffb12969d8a74da9bf121437f1"
        ));
    }

    /// One HTTP request received by `serve_once`: lowercase headers and the raw body.
    struct Received {
        head: String,
        headers: std::collections::HashMap<String, String>,
        body: Vec<u8>,
    }

    /// A one-shot HTTP/1.1 server answering `response_body` with 200.
    async fn serve_once(response_body: &'static str) -> (String, tokio::task::JoinHandle<Received>) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap().to_string();
        let handle = tokio::spawn(async move {
            let (mut sock, _) = listener.accept().await.unwrap();
            let mut buf = Vec::new();
            let mut chunk = [0u8; 8192];
            let header_end = loop {
                let n = sock.read(&mut chunk).await.unwrap();
                buf.extend_from_slice(&chunk[..n]);
                if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                    break i + 4;
                }
            };
            let head = String::from_utf8_lossy(&buf[..header_end]).to_string();
            let headers: std::collections::HashMap<String, String> = head
                .lines()
                .skip(1)
                .filter_map(|l| l.split_once(':'))
                .map(|(k, v)| (k.trim().to_ascii_lowercase(), v.trim().to_string()))
                .collect();
            let len: usize = headers.get("content-length").and_then(|v| v.parse().ok()).unwrap_or(0);
            while buf.len() < header_end + len {
                let n = sock.read(&mut chunk).await.unwrap();
                if n == 0 {
                    break;
                }
                buf.extend_from_slice(&chunk[..n]);
            }
            let reply = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{response_body}",
                response_body.len()
            );
            sock.write_all(reply.as_bytes()).await.unwrap();
            Received { head, headers, body: buf[header_end..].to_vec() }
        });
        (addr, handle)
    }

    #[tokio::test]
    async fn streams_r2_uploads_with_a_length_and_a_signature() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("clip.mp4");
        let data: Vec<u8> = (0..700_000u32).map(|i| (i % 251) as u8).collect();
        std::fs::write(&path, &data).unwrap();
        let (addr, server) = serve_once("").await;
        let mut creds = Creds::new();
        for (k, v) in [("account_id", "acc"), ("access_key_id", "AK"), ("secret_access_key", "SK"), ("bucket", "b")] {
            creds.insert(k.into(), v.into());
        }
        let mut r2 = R2::new(&creds);
        r2.base = format!("http://{addr}");
        r2.host = addr.clone();
        let seen = std::sync::Mutex::new(Vec::new());
        put_object(&reqwest::Client::new(), &r2, "clipping-studio/j-c-v1.mp4", &path, &|p| seen.lock().unwrap().push(p), &CancellationToken::new())
            .await
            .unwrap();
        let got = server.await.unwrap();
        assert!(got.head.starts_with("PUT /b/clipping-studio/j-c-v1.mp4 HTTP/1.1"), "{}", got.head);
        assert_eq!(got.headers["content-length"], "700000");
        assert!(!got.headers.contains_key("transfer-encoding"));
        assert_eq!(got.headers["x-amz-content-sha256"], hex::encode(Sha256::digest(&data)));
        assert!(got.headers["authorization"].contains("SignedHeaders=content-type;host;x-amz-content-sha256;x-amz-date"));
        assert_eq!(got.body, data);
        assert_eq!(seen.lock().unwrap().last(), Some(&1.0));
    }

    #[tokio::test]
    async fn uploads_cloudinary_chunks_with_signed_fields() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("clip.mp4");
        std::fs::write(&path, b"0123456789").unwrap();
        let (addr, server) = serve_once(r#"{"secure_url":"https://res.cloudinary.com/x/video/upload/v1/c.mp4"}"#).await;
        let fields = vec![("public_id".to_string(), "j-c-v1".to_string()), ("signature".to_string(), "sig".to_string())];
        let url = upload_cloudinary_to(
            &reqwest::Client::new(),
            &format!("http://{addr}/v1_1/demo/video/upload"),
            &fields,
            &path,
            &|_| {},
            &CancellationToken::new(),
        )
        .await
        .unwrap();
        assert_eq!(url, "https://res.cloudinary.com/x/video/upload/v1/c.mp4");
        let got = server.await.unwrap();
        assert_eq!(got.headers["content-range"], "bytes 0-9/10");
        assert_eq!(got.headers["x-unique-upload-id"].len(), 32);
        let body = String::from_utf8_lossy(&got.body);
        assert!(body.contains("name=\"public_id\"\r\n\r\nj-c-v1"));
        assert!(body.contains("filename=\"clip.mp4\""));
        assert!(body.contains("0123456789"));
    }

    #[test]
    fn encodes_s3_paths() {
        assert_eq!(encode_path("clipping-studio/a b+c.mp4"), "clipping-studio/a%20b%2Bc.mp4");
        assert_eq!(uri_encode("x~y_z.1"), "x~y_z.1");
    }

    #[test]
    fn signs_cloudinary_params_sorted() {
        let mut params = BTreeMap::new();
        params.insert("timestamp", "1315060510".to_string());
        params.insert("public_id", "sample_image".to_string());
        params.insert("eager", "w_400,h_300,c_pad|w_260,h_200,c_crop".to_string());
        // Example from Cloudinary's "Generating authentication signatures" docs.
        assert_eq!(
            cloudinary_signature(&params, "abcd"),
            "bfd09f95f331f558cbd1320e67aa8d488770583e"
        );
    }

    #[test]
    fn reads_s3_errors() {
        let body = "<Error><Code>AccessDenied</Code><Message>Access Denied</Message></Error>";
        assert_eq!(s3_error(403, body), "AccessDenied: Access Denied");
        assert_eq!(s3_error(500, "oops"), "HTTP 500");
    }

    #[test]
    fn reports_missing_fields() {
        let mut creds = Creds::new();
        creds.insert("cloud_name".into(), "demo".into());
        creds.insert("api_key".into(), " ".into());
        assert_eq!(missing("cloudinary", &creds).unwrap(), vec!["API key", "API secret"]);
        assert!(fields("dropbox").is_err());
    }
}
