//! Setting up sign-in with company accounts.

use axum::Json;
use axum::extract::State;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::audit::{self, Kind};
use crate::auth::User;
use crate::directory::{self, Refusal, Settings};
use crate::error::{Result, internal, invalid};
use crate::{App, git};

/// The password is never sent back, only whether there is one.
pub async fn get(State(app): State<App>, user: User) -> Result<Json<Value>> {
    user.require_admin()?;
    let settings = directory::settings(&app.read())?;
    let mut shown = json!(settings);
    shown["reader_password"] = json!("");
    shown["is_password_set"] = json!(!settings.reader_password.is_empty());
    Ok(Json(shown))
}

#[derive(Deserialize)]
pub struct Changes {
    #[serde(flatten)]
    settings: Settings,
    /// Whether to go on using the password we have, rather than the one given.
    keep_password: bool,
}

/// Saves the settings. They have to work before they can be turned on, so that a mistake locks nobody out.
pub async fn update(State(app): State<App>, user: User, Json(changes): Json<Changes>) -> Result<Json<Value>> {
    user.require_admin()?;
    let mut new = changes.settings;
    for text in [&mut new.address, &mut new.certificate, &mut new.reader, &mut new.base, &mut new.group] {
        *text = text.trim().to_owned();
    }
    let before = directory::settings(&app.read())?;
    if changes.keep_password {
        // Otherwise someone could have the password sent to a server of their own.
        if new.address != before.address && !before.reader_password.is_empty() {
            return Err(invalid("The address has changed, so type the password again."));
        }
        new.reader_password = before.reader_password;
    }
    let mut found = None;
    if new.is_on {
        if !new.address.starts_with("ldap://") && !new.address.starts_with("ldaps://") {
            return Err(invalid("The address must look like ldaps://directory.example.com."));
        }
        if new.base.is_empty() {
            return Err(invalid("Say which part of the directory people are in."));
        }
        if !new.certificate.is_empty() {
            git::certificates(&new.certificate).map_err(invalid)?;
        }
        let count = directory::test(&new).await.map_err(|refusal| match refusal {
            Refusal::Broken(problem) => invalid(problem),
            Refusal::Wrong => invalid("The directory refused to answer."),
        })?;
        if count == 0 {
            return Err(invalid(
                "That works, but there is nobody in that part of the directory. Check where people are, and the group.",
            ));
        }
        found = Some(count);
    }
    let db = app.db();
    let text = serde_json::to_string(&new).map_err(internal)?;
    db.execute("INSERT OR REPLACE INTO settings (name, value) VALUES ('directory', ?)", [text])?;
    let what = match (before.is_on, new.is_on) {
        (_, true) => format!("let people sign in with company accounts from {}", new.address),
        (true, false) => "turned off company accounts".to_owned(),
        (false, false) => "changed the settings for company accounts".to_owned(),
    };
    audit::note(&db, user.id, Kind::Settings, what)?;
    Ok(Json(json!({ "found": found })))
}
