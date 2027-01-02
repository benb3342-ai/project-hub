//! Setting up the mail server, and choosing what to be emailed about.

use axum::Json;
use axum::extract::State;
use serde::Deserialize;
use serde_json::{Value, json};

use super::in_background;
use crate::App;
use crate::audit::{self, Kind};
use crate::auth::User;
use crate::error::{Result, internal, invalid};
use crate::mail::{self, Settings};

/// The password is never sent back, only whether there is one.
pub async fn get(State(app): State<App>, user: User) -> Result<Json<Value>> {
    user.require_admin()?;
    let db = app.read();
    let settings = mail::settings(&db)?;
    let mut shown = json!(settings);
    shown["password"] = json!("");
    shown["is_password_set"] = json!(!settings.password.is_empty());
    shown["problem"] = json!(mail::problem(&db)?);
    Ok(Json(shown))
}

#[derive(Deserialize)]
pub struct Changes {
    #[serde(flatten)]
    settings: Settings,
    /// Whether to go on using the password we have, rather than the one given.
    keep_password: bool,
}

pub async fn update(State(app): State<App>, user: User, Json(changes): Json<Changes>) -> Result<Json<Value>> {
    user.require_admin()?;
    let mut new = changes.settings;
    for text in [&mut new.host, &mut new.certificate, &mut new.username, &mut new.sender, &mut new.site] {
        *text = text.trim().to_owned();
    }
    new.site = new.site.trim_end_matches('/').to_owned();
    if new.is_on {
        if new.host.is_empty() || new.port == 0 {
            return Err(invalid("Say which mail server to use, and its port."));
        }
        if !["tls", "starttls", "none"].contains(&new.security.as_str()) {
            return Err(invalid("Choose how to connect to the mail server."));
        }
        if !new.sender.contains('@') {
            return Err(invalid("Say which address the emails should come from."));
        }
        if !new.site.starts_with("http://") && !new.site.starts_with("https://") {
            return Err(invalid("The address of Project Hub must look like https://hub.example.com."));
        }
    }
    let mut db = app.db();
    let tx = db.transaction()?;
    let before = mail::settings(&tx)?;
    if changes.keep_password {
        // Otherwise someone could have the password sent to a server of their own.
        if new.host != before.host && !before.password.is_empty() {
            return Err(invalid("The mail server has changed, so type the password again."));
        }
        new.password = before.password;
    }
    let text = serde_json::to_string(&new).map_err(internal)?;
    tx.execute("INSERT OR REPLACE INTO settings (name, value) VALUES ('mail', ?)", [text])?;
    tx.execute("DELETE FROM settings WHERE name = 'mail_problem'", [])?;
    if new.is_on && !before.is_on {
        // Start with what happens from now on, not with everything people haven't read.
        tx.execute("UPDATE notifications SET is_emailed = 1 WHERE NOT is_emailed", [])?;
    }
    let what = match (before.is_on, new.is_on) {
        (_, true) => format!("set emails to be sent through {}", new.host),
        (true, false) => "turned off emails".to_owned(),
        (false, false) => "changed the settings for emails".to_owned(),
    };
    audit::note(&tx, user.id, Kind::Settings, what)?;
    tx.commit()?;
    Ok(Json(json!({ "ok": true })))
}

/// Sends the administrator an email, to show that the saved settings work.
pub async fn send_test(State(app): State<App>, user: User) -> Result<Json<Value>> {
    user.require_admin()?;
    let (settings, name, email) = {
        let db = app.db();
        let sql = "SELECT name, email FROM users WHERE id = ?";
        let (name, email): (String, String) = db.query_row(sql, [user.id], |row| Ok((row.get(0)?, row.get(1)?)))?;
        (mail::settings(&db)?, name, email)
    };
    if !settings.is_on {
        return Err(invalid("Turn on emails and save first."));
    }
    let to = email.clone();
    in_background(move || {
        let text = format!("Emails from Project Hub are working.\n\n{}\n", settings.site);
        mail::send(&settings, (&name, &to), "Emails from Project Hub are working", text)
    })
    .await?
    .map_err(|failure| invalid(failure.reason))?;
    Ok(Json(json!({ "email": email })))
}

#[derive(Deserialize)]
pub struct Choice {
    email_news: String,
}

/// Chooses what you are emailed about.
pub async fn choose_news(State(app): State<App>, user: User, Json(choice): Json<Choice>) -> Result<Json<Value>> {
    if !["none", "mine", "all"].contains(&choice.email_news.as_str()) {
        return Err(invalid("Choose what to be emailed about."));
    }
    app.db().execute("UPDATE users SET email_news = ? WHERE id = ?", rusqlite::params![choice.email_news, user.id])?;
    Ok(Json(json!({ "ok": true })))
}
