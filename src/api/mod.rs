//! The JSON API. The web interface uses only what is listed here.

mod accounts;
mod admin;
mod attachments;
mod home;
mod items;
mod projects;
mod sprints;

use axum::Router;
use axum::extract::DefaultBodyLimit;
use axum::middleware;
use axum::routing::{delete, get, patch, post, put};
use serde_json::Value;

use crate::error::{AppError, Result, invalid, not_found};
use crate::{App, web};

pub fn router(app: App) -> Router {
    let api = Router::new()
        // Signing in
        .route("/status", get(accounts::status))
        .route("/setup", post(accounts::setup))
        .route("/login", post(accounts::login))
        .route("/logout", post(accounts::logout))
        .route("/me", get(accounts::me))
        .route("/me/password", post(accounts::change_password))
        // The whole installation
        .route("/users", get(accounts::list_users).post(accounts::create_user))
        .route("/users/{id}", patch(accounts::update_user))
        .route("/skills", get(admin::list_skills).post(admin::create_skill))
        .route("/skills/{id}", delete(admin::delete_skill))
        .route("/admin/backup", get(admin::backup))
        .route("/home", get(home::home))
        // Projects
        .route("/projects", get(projects::list).post(projects::create))
        // Reading a project uses its key (WEB); everything else uses its number.
        .route("/projects/{id}", get(projects::get_by_key).patch(projects::update))
        .route("/projects/{id}/members/{user_id}", put(projects::set_member).delete(projects::remove_member))
        .route("/projects/{id}/states", post(projects::create_state))
        .route("/projects/{id}/labels", post(projects::create_label))
        .route("/projects/{id}/teams", post(projects::create_team))
        .route("/projects/{id}/sprints", post(sprints::create))
        .route("/projects/{id}/items", get(items::list).post(items::create))
        .route("/states/{id}", patch(projects::update_state).delete(projects::delete_state))
        .route("/labels/{id}", patch(projects::update_label).delete(projects::delete_label))
        .route("/teams/{id}", patch(projects::update_team).delete(projects::delete_team))
        // Sprints
        .route("/sprints/{id}", patch(sprints::update).delete(sprints::delete))
        .route("/sprints/{id}/start", post(sprints::start))
        .route("/sprints/{id}/complete", post(sprints::complete))
        .route("/sprints/{id}/burndown", get(sprints::burndown))
        // Work items
        .route("/items/by-key/{key}", get(items::get_by_key))
        .route("/items/{id}", patch(items::update).delete(items::delete))
        .route("/items/{id}/move", post(items::move_item))
        .route("/items/{id}/comments", post(items::add_comment))
        .route("/comments/{id}", patch(items::edit_comment).delete(items::delete_comment))
        .route("/items/{id}/attachments", post(attachments::upload).layer(DefaultBodyLimit::max(attachments::MAX_SIZE)))
        .route("/attachments/{id}", get(attachments::download).delete(attachments::delete))
        .fallback(|| async { not_found("That address") });

    Router::new()
        .nest("/api", api)
        .fallback(web::serve)
        .layer(middleware::from_fn(web::security_headers))
        .with_state(app)
}

/// Tidies text someone typed, and checks it isn't empty or too long.
fn required_text(value: &str, what: &str, max_length: usize) -> Result<String> {
    let text = value.trim();
    if text.is_empty() {
        return Err(invalid(format!("{what} can't be empty.")));
    }
    if text.chars().count() > max_length {
        return Err(invalid(format!("{what} can be at most {max_length} characters.")));
    }
    Ok(text.to_owned())
}

/// Reads an optional date in the form 2027-01-31. An empty value means no date.
fn optional_date(value: &Value) -> Result<Option<String>> {
    match value {
        Value::Null => Ok(None),
        Value::String(text) if text.is_empty() => Ok(None),
        Value::String(text) if is_date(text) => Ok(Some(text.clone())),
        _ => Err(invalid("Dates must look like 2027-01-31.")),
    }
}

fn is_date(text: &str) -> bool {
    let bytes = text.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return false;
    }
    let number = |range: std::ops::Range<usize>| {
        let part = &bytes[range];
        part.iter().all(u8::is_ascii_digit).then(|| part.iter().fold(0, |n, d| n * 10 + u32::from(d - b'0')))
    };
    let (Some(year), Some(month), Some(day)) = (number(0..4), number(5..7), number(8..10)) else {
        return false;
    };
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return false,
    };
    (1..=days).contains(&day)
}

fn check_date_order(start: Option<&str>, end: Option<&str>) -> Result<()> {
    match (start, end) {
        (Some(start), Some(end)) if start > end => Err(invalid("The start date must be before the end date.")),
        _ => Ok(()),
    }
}

/// Runs slow work, such as password hashing, without holding up other requests.
async fn in_background<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Result<T> {
    tokio::task::spawn_blocking(work).await.map_err(|cause| -> AppError { crate::error::internal(cause) })
}

#[cfg(test)]
mod tests {
    use super::is_date;

    #[test]
    fn dates_are_checked_against_the_calendar() {
        assert!(is_date("2028-02-29"));
        assert!(!is_date("2027-02-29"));
        assert!(!is_date("2027-13-01"));
        assert!(!is_date("2027-1-01"));
        assert!(!is_date("2027-01-0é"));
    }
}
