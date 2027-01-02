//! Sends people what is new in their inbox by email, through the team's own mail server.
//!
//! Nothing is sent until an administrator sets up the mail server. An email waits a few minutes, so that
//! several changes arrive together, and what someone has read in the meantime isn't sent at all.

use std::time::Duration;

use lettre::message::Mailbox;
use lettre::message::header::ContentType;
use lettre::transport::smtp::authentication::Credentials;
use lettre::transport::smtp::client::{Certificate, CertificateStore, Tls, TlsParameters};
use lettre::{Message, SmtpTransport, Transport};
use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::api::notifications::find;
use crate::auth::User;
use crate::error::{Result, internal};
use crate::{App, db};

const MINUTES_TO_WAIT: i64 = 5;
/// How many lines one email has before it says how many more there are.
const MOST_LINES: usize = 50;
const LONGEST_QUOTE: usize = 300;

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub is_on: bool,
    pub host: String,
    pub port: u16,
    /// "tls" from the start, "starttls" once connected, or "none".
    pub security: String,
    /// The certificate authority to trust, when the mail server doesn't use a public one.
    pub certificate: String,
    /// Empty if the mail server doesn't ask for one.
    pub username: String,
    pub password: String,
    /// The address that emails come from.
    pub sender: String,
    /// Where people open Project Hub, for the links in emails.
    pub site: String,
}

pub fn settings(db: &Connection) -> Result<Settings> {
    let saved: Option<String> = db::value(db, "SELECT value FROM settings WHERE name = 'mail'", [])?;
    saved.map(|text| serde_json::from_str(&text).map_err(internal)).transpose().map(Option::unwrap_or_default)
}

/// What went wrong the last time we tried to send something, if anything did.
pub fn problem(db: &Connection) -> Result<Option<String>> {
    if !settings(db)?.is_on {
        return Ok(None);
    }
    let found: Option<String> = db::value(db, "SELECT value FROM settings WHERE name = 'mail_problem'", [])?;
    Ok(found.filter(|problem| !problem.is_empty()))
}

fn transport(settings: &Settings) -> std::result::Result<SmtpTransport, String> {
    let trust = || -> std::result::Result<TlsParameters, String> {
        let mut builder = TlsParameters::builder(settings.host.clone());
        if !settings.certificate.is_empty() {
            let certificate = Certificate::from_pem(settings.certificate.as_bytes());
            let certificate = certificate.map_err(|_| "The mail server's certificate can't be read.")?;
            builder = builder.certificate_store(CertificateStore::None).add_root_certificate(certificate);
        }
        builder.build().map_err(|cause| cause.to_string())
    };
    let tls = match settings.security.as_str() {
        "tls" => Tls::Wrapper(trust()?),
        "starttls" => Tls::Required(trust()?),
        _ => Tls::None,
    };
    let mut builder = SmtpTransport::builder_dangerous(&settings.host)
        .port(settings.port)
        .tls(tls)
        .timeout(Some(Duration::from_secs(20)));
    if !settings.username.is_empty() {
        builder = builder.credentials(Credentials::new(settings.username.clone(), settings.password.clone()));
    }
    Ok(builder.build())
}

/// An email that couldn't be sent.
pub struct Failure {
    pub reason: String,
    /// Whether the mail server turned down this one email, rather than not working at all.
    is_final: bool,
}

/// Sends one email. This waits for the mail server, so don't hold the database at the time.
pub fn send(settings: &Settings, to: (&str, &str), subject: &str, text: String) -> std::result::Result<(), Failure> {
    let bad = |what: &str| Failure { reason: format!("{what} isn't a good email address."), is_final: true };
    let (name, address) = to;
    let to = Mailbox::new(Some(name.to_owned()), address.parse().map_err(|_| bad(address))?);
    let from = Mailbox::new(
        Some("Project Hub".into()),
        settings.sender.parse().map_err(|_| Failure { is_final: false, ..bad(&settings.sender) })?,
    );
    let email = Message::builder()
        .from(from)
        .to(to)
        .subject(subject)
        // Stops out-of-office replies coming back.
        .raw_header(lettre::message::header::HeaderValue::new(
            lettre::message::header::HeaderName::new_from_ascii_str("Auto-Submitted"),
            "auto-generated".into(),
        ))
        .header(ContentType::TEXT_PLAIN)
        .body(text)
        .map_err(|cause| Failure { reason: cause.to_string(), is_final: true })?;
    let transport = transport(settings).map_err(|reason| Failure { reason, is_final: false })?;
    transport.send(&email).map(|_| ()).map_err(|cause| Failure {
        reason: explain(settings, &cause),
        is_final: cause.status().is_some_and(|code| (550..=553).contains(&u16::from(code))),
    })
}

fn explain(settings: &Settings, cause: &lettre::transport::smtp::Error) -> String {
    let host = &settings.host;
    if cause.is_timeout() {
        format!("{host} took too long to answer.")
    } else if cause.status().is_some_and(|code| u16::from(code) == 535) {
        format!("{host} didn't accept the username and password.")
    } else if cause.is_tls() || cause.to_string().contains("certificate") {
        format!("Project Hub couldn't make a private connection to {host}: {cause}")
    } else if cause.status().is_some() {
        format!("{host} turned it down: {cause}")
    } else {
        format!("Project Hub couldn't reach {host}: {cause}")
    }
}

pub async fn keep_sending(app: App) {
    let mut every_minute = tokio::time::interval(Duration::from_secs(60));
    loop {
        every_minute.tick().await;
        let app = app.clone();
        let _ = tokio::task::spawn_blocking(move || {
            if let Err(problem) = send_news(&app, MINUTES_TO_WAIT) {
                eprintln!("error: could not send emails: {}", problem.message);
            }
        })
        .await;
    }
}

/// Sends everyone the news that has waited for so many minutes, with whatever has come in since.
pub fn send_news(app: &App, minutes: i64) -> Result<()> {
    let (settings, people) = {
        let db = app.db();
        let settings = settings(&db)?;
        if !settings.is_on {
            return Ok(());
        }
        // Nobody needs an email about what they have read, or don't want.
        db.execute(
            "UPDATE notifications SET is_emailed = 1 WHERE NOT is_emailed AND (is_read OR user_id IN
                 (SELECT id FROM users WHERE email_news = 'none' OR NOT is_active OR is_gone))",
            [],
        )?;
        db.execute(
            "UPDATE notifications SET is_emailed = 1 WHERE NOT is_emailed AND kind IN ('changed', 'commented')
                 AND user_id IN (SELECT id FROM users WHERE email_news = 'mine')",
            [],
        )?;
        let people = db::rows(
            &db,
            "SELECT id, name, email, is_admin FROM users WHERE id IN
                 (SELECT user_id FROM notifications WHERE NOT is_emailed
                  AND unixepoch(created_at) <= unixepoch('now') - ?)",
            [minutes * 60],
        )?;
        (settings, people)
    };
    let mut problem = String::new();
    for person in &people {
        let id = person["id"].as_i64().unwrap_or_default();
        let user = User { id, is_admin: person["is_admin"] == true, is_script: false };
        let (news, newest) = {
            let db = app.db();
            let newest: Option<Option<i64>> =
                db::value(&db, "SELECT max(id) FROM notifications WHERE user_id = ?", [id])?;
            (find(&db, &user, "NOT is_emailed AND NOT is_read")?, newest.flatten())
        };
        // There may be nothing left, if it was all in a project they have been taken out of.
        if !news.is_empty() {
            let (subject, text) = write(&settings, &news);
            let to = (person["name"].as_str().unwrap_or_default(), person["email"].as_str().unwrap_or_default());
            if let Err(failure) = send(&settings, to, &subject, text) {
                problem = failure.reason;
                if !failure.is_final {
                    // The mail server isn't working, so leave everything for the next time.
                    break;
                }
            }
        }
        app.db().execute(
            "UPDATE notifications SET is_emailed = 1 WHERE user_id = ? AND NOT is_emailed AND id <= ?",
            params![id, newest],
        )?;
    }
    if !people.is_empty() {
        app.db().execute("INSERT OR REPLACE INTO settings (name, value) VALUES ('mail_problem', ?)", [problem])?;
    }
    Ok(())
}

/// Writes the subject and the text of an email.
fn write(settings: &Settings, news: &[Value]) -> (String, String) {
    let text = |line: &Value, name: &str| line[name].as_str().unwrap_or_default().to_owned();
    let title = |line: &Value| match line["item_key"].as_str() {
        Some(key) => format!("{key} {}", text(line, "title")),
        None => text(line, "title"),
    };
    let address = |line: &Value| match line["item_key"].as_str() {
        Some(key) => format!("{}/p/{}/board?item={key}", settings.site, text(line, "project_key")),
        None => format!("{}/p/{}/wiki/{}", settings.site, text(line, "project_key"), line["page_id"]),
    };
    // Keep what is about the same thing together, in the order it happened.
    let mut subjects: Vec<(String, String, Vec<String>)> = Vec::new();
    for line in news.iter().take(MOST_LINES).rev() {
        let (title, address) = (title(line), address(line));
        let place = subjects.iter().position(|(_, other, _)| *other == address).unwrap_or_else(|| {
            subjects.push((title, address, Vec::new()));
            subjects.len() - 1
        });
        subjects[place].2.push(describe(line));
    }
    let subject = match subjects.as_slice() {
        [(title, ..)] => title.clone(),
        _ => format!("{} updates in Project Hub", news.len()),
    };
    let mut body = String::new();
    for (title, address, lines) in &subjects {
        body += &format!("{title}\n{address}\n\n{}\n\n\n", lines.join("\n"));
    }
    if news.len() > MOST_LINES {
        body += &format!("There are {} more in your inbox: {}/inbox\n\n", news.len() - MOST_LINES, settings.site);
    }
    body += &format!("--\nChoose what Project Hub emails you about: {}/account\n", settings.site);
    (subject, body)
}

/// Says what happened in a few words. The inbox has the whole of it.
fn describe(line: &Value) -> String {
    let text = |name: &str| line[name].as_str().filter(|text| !text.is_empty());
    let who = text("made_by").or(text("user_name")).unwrap_or("Someone");
    let what = match line["kind"].as_str().unwrap_or_default() {
        "due" => return format!("This is due on {}.", text("due_date").unwrap_or_default()),
        "assigned" => "assigned this to you".to_owned(),
        "mentioned" => "mentioned you".to_owned(),
        "commented" => "commented".to_owned(),
        _ => {
            let field = text("field").unwrap_or_default();
            let name = match field {
                "" => return format!("{who} edited this page."),
                "state_id" => "status",
                "assignee_id" => "assignee",
                "sprint_id" => "sprint",
                "team_id" => "team",
                "parent_id" => "parent",
                "skill_id" => "skill needed",
                "start_date" => "start date",
                "due_date" => "due date",
                "title" | "type" | "priority" | "points" | "hours" | "labels" | "helpers" => field,
                "description" => return format!("{who} edited the description."),
                // A project's own fields.
                own if own.starts_with("field:") => &own["field:".len()..],
                // The rest need more words than an email is worth.
                _ => return format!("{who} made a change."),
            };
            match (text("old_value"), text("new_value")) {
                (Some(before), Some(after)) => format!("changed the {name} from {before} to {after}"),
                (None, Some(after)) => format!("set the {name} to {after}"),
                (Some(before), None) => format!("removed the {name} (was {before})"),
                (None, None) => format!("changed the {name}"),
            }
        }
    };
    match text("comment") {
        Some(comment) => {
            let short: String = comment.chars().take(LONGEST_QUOTE).collect();
            let end = if comment.chars().count() >= LONGEST_QUOTE { "…" } else { "" };
            let quoted = short.lines().map(|line| format!("> {line}")).collect::<Vec<_>>().join("\n");
            format!("{who} {what}:\n{quoted}{end}")
        }
        None => format!("{who} {what}."),
    }
}
