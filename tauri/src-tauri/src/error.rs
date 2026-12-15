//! One error type for every command. It serializes to `{ kind, status, message }` so the
//! frontend can turn it into the same `ApiError` it already uses for HTTP responses.

use serde::ser::SerializeStruct;
use serde::{Serialize, Serializer};

#[derive(Debug, thiserror::Error)]
pub enum AppError {
    #[error("{0}")]
    Message(String),
    #[error("{0}")]
    Invalid(String),
    #[error("{0}")]
    NotFound(String),
    #[error("{0}")]
    Conflict(String),
    #[error("Silakan masuk terlebih dahulu untuk {0}.")]
    AuthRequired(String),
    #[error("Dibatalkan.")]
    Cancelled,
    #[error("{0}")]
    Timeout(String),
    #[error("Database: {0}")]
    Db(#[from] rusqlite::Error),
    #[error("File: {0}")]
    Io(#[from] std::io::Error),
    #[error("JSON: {0}")]
    Json(#[from] serde_json::Error),
    #[error("{}", network_message(.0))]
    Http(#[from] reqwest::Error),
    #[error("Keychain: {0}")]
    Secret(String),
    #[error("Tauri: {0}")]
    Tauri(#[from] tauri::Error),
}

pub type AppResult<T> = Result<T, AppError>;

/// What went wrong with a request, in words, plus the lowest-level cause for support.
fn network_message(err: &reqwest::Error) -> String {
    let what = if err.is_timeout() {
        "Server tidak menjawab tepat waktu. Periksa koneksi internet, lalu coba lagi."
    } else if err.is_connect() {
        "Tidak bisa terhubung ke server. Periksa koneksi internet, lalu coba lagi."
    } else if err.is_builder() {
        "Alamat server tidak valid."
    } else if err.is_decode() || err.is_body() {
        "Jawaban server tidak bisa dibaca."
    } else {
        "Gagal menghubungi server."
    };
    let mut cause: &dyn std::error::Error = err;
    while let Some(next) = cause.source() {
        cause = next;
    }
    format!("{what} ({cause})")
}

impl AppError {
    pub fn msg(message: impl Into<String>) -> AppError {
        AppError::Message(message.into())
    }

    pub fn kind(&self) -> &'static str {
        match self {
            AppError::Message(_) => "error",
            AppError::Invalid(_) => "invalid",
            AppError::NotFound(_) => "not_found",
            AppError::Conflict(_) => "conflict",
            AppError::AuthRequired(_) => "auth_required",
            AppError::Cancelled => "cancelled",
            AppError::Timeout(_) => "timeout",
            AppError::Db(_) => "database",
            AppError::Io(_) => "io",
            AppError::Json(_) => "json",
            AppError::Http(_) => "network",
            AppError::Secret(_) => "secret",
            AppError::Tauri(_) => "tauri",
        }
    }

    /// HTTP-like status so the frontend's existing `ApiError.status` checks keep working.
    pub fn status(&self) -> u16 {
        match self {
            AppError::Invalid(_) => 400,
            AppError::AuthRequired(_) => 401,
            AppError::NotFound(_) => 404,
            AppError::Conflict(_) => 409,
            AppError::Timeout(_) => 408,
            AppError::Http(_) => 502,
            _ => 500,
        }
    }
}

impl From<keyring::Error> for AppError {
    fn from(err: keyring::Error) -> Self {
        AppError::Secret(err.to_string())
    }
}

impl Serialize for AppError {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut s = serializer.serialize_struct("AppError", 3)?;
        s.serialize_field("kind", self.kind())?;
        s.serialize_field("status", &self.status())?;
        s.serialize_field("message", &self.to_string())?;
        s.end()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serializes_for_the_frontend() {
        let json = serde_json::to_value(AppError::NotFound("Proyek tidak ditemukan.".into())).unwrap();
        assert_eq!(json["kind"], "not_found");
        assert_eq!(json["status"], 404);
        assert_eq!(json["message"], "Proyek tidak ditemukan.");
    }

    #[test]
    fn auth_errors_map_to_401() {
        let err = AppError::AuthRequired("membuat proyek".into());
        assert_eq!(err.status(), 401);
        assert!(err.to_string().contains("membuat proyek"));
    }

    #[test]
    fn network_errors_say_what_happened() {
        // The address users typed before the server was built in: no `http://`.
        let err = reqwest::Client::new().get("43.173.20.240:18080").build().unwrap_err();
        let text = AppError::from(err).to_string();
        assert!(text.starts_with("Alamat server tidak valid. ("), "{text}");
        assert!(!text.contains("builder error"), "{text}");
    }
}
