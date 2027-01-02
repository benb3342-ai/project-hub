//! The one error type every request handler returns.

use axum::Json;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde_json::json;

#[derive(Debug)]
pub struct AppError {
    pub status: StatusCode,
    /// Shown to the person using the tool, so write it for them.
    pub message: String,
}

pub type Result<T> = std::result::Result<T, AppError>;

fn error(status: StatusCode, message: impl Into<String>) -> AppError {
    AppError { status, message: message.into() }
}

pub fn invalid(message: impl Into<String>) -> AppError {
    error(StatusCode::UNPROCESSABLE_ENTITY, message)
}

pub fn conflict(message: impl Into<String>) -> AppError {
    error(StatusCode::CONFLICT, message)
}

pub fn forbidden(message: impl Into<String>) -> AppError {
    error(StatusCode::FORBIDDEN, message)
}

pub fn not_found(what: &str) -> AppError {
    error(StatusCode::NOT_FOUND, format!("{what} was not found."))
}

pub fn unauthorised(message: impl Into<String>) -> AppError {
    error(StatusCode::UNAUTHORIZED, message)
}

pub fn too_many_attempts() -> AppError {
    error(StatusCode::TOO_MANY_REQUESTS, "Too many failed attempts. Try again in 15 minutes.")
}

pub fn too_busy(message: impl Into<String>) -> AppError {
    error(StatusCode::TOO_MANY_REQUESTS, message)
}

/// When something that we depend on isn't answering.
pub fn unavailable(message: impl Into<String>) -> AppError {
    error(StatusCode::SERVICE_UNAVAILABLE, message)
}

/// For faults that are ours, not the person's. The detail goes to the log only.
pub fn internal(detail: impl std::fmt::Display) -> AppError {
    eprintln!("error: {detail}");
    error(StatusCode::INTERNAL_SERVER_ERROR, "Something went wrong on the server.")
}

impl From<rusqlite::Error> for AppError {
    fn from(cause: rusqlite::Error) -> Self {
        if let rusqlite::Error::SqliteFailure(code, _) = &cause
            && code.extended_code.get() == rusqlite::ffi::SQLITE_CONSTRAINT_UNIQUE
        {
            return conflict("That name is already in use.");
        }
        internal(cause)
    }
}

impl From<std::io::Error> for AppError {
    fn from(cause: std::io::Error) -> Self {
        internal(cause)
    }
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        (self.status, Json(json!({ "error": self.message }))).into_response()
    }
}
