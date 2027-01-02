//! The request form: how people outside a project ask it for work. Requests wait in a queue until
//! someone in the project accepts them, which makes a work item, or declines them.

use axum::Json;
use axum::extract::{Path, State};
use chrono::NaiveDate;
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use super::{items, optional_date, required_text, templates};
use crate::audit::{self, Kind};
use crate::auth::{Role, User, Visitor, random_token, require_role};
use crate::error::{Result, conflict, internal, invalid, not_found, too_busy, unauthorised};
use crate::{App, db};

const MOST_QUESTIONS: usize = 20;
const LONGEST_TEXT: usize = 20_000;
/// Stops someone with a public form's address from filling the disk.
const MOST_WAITING: i64 = 500;
const MOST_FROM_STRANGERS_AN_HOUR: i64 = 30;

#[derive(Deserialize, Serialize)]
struct Question {
    text: String,
    is_needed: bool,
}

#[derive(Deserialize)]
pub struct Form {
    is_open: bool,
    is_public: bool,
    #[serde(default)]
    intro: String,
    #[serde(default)]
    questions: Vec<Question>,
}

fn questions_in(stored: &Value) -> Result<Vec<Question>> {
    serde_json::from_str(stored.as_str().unwrap_or_default()).map_err(internal)
}

/// The form as it is set up, or null if nobody has done that yet.
pub async fn get_form(State(app): State<App>, user: User, Path(project_id): Path<i64>) -> Result<Json<Value>> {
    let db = app.read();
    require_role(&db, &user, project_id, Role::Member)?;
    let sql = "SELECT is_open, is_public, token, intro, questions FROM request_forms WHERE project_id = ?";
    let Some(mut form) = db::row(&db, sql, [project_id])? else { return Ok(Json(Value::Null)) };
    form["questions"] = json!(questions_in(&form["questions"])?);
    Ok(Json(form))
}

pub async fn set_form(
    State(app): State<App>,
    user: User,
    Path(project_id): Path<i64>,
    Json(mut form): Json<Form>,
) -> Result<Json<Value>> {
    if form.intro.chars().count() > LONGEST_TEXT {
        return Err(invalid("The introduction is too long."));
    }
    if form.questions.len() > MOST_QUESTIONS {
        return Err(invalid(format!("Ask at most {MOST_QUESTIONS} questions.")));
    }
    for question in &mut form.questions {
        question.text = required_text(&question.text, "A question", 300)?;
    }
    let db = app.db();
    require_role(&db, &user, project_id, Role::Admin)?;
    let before: Option<(bool, bool)> = db
        .query_row("SELECT is_open, is_public FROM request_forms WHERE project_id = ?", [project_id], |row| {
            Ok((row.get(0)?, row.get(1)?))
        })
        .optional()?;
    db.execute(
        "INSERT INTO request_forms (project_id, is_open, is_public, token, intro, questions) VALUES (?, ?, ?, ?, ?, ?)
         ON CONFLICT DO UPDATE SET is_open = excluded.is_open, is_public = excluded.is_public,
                                   intro = excluded.intro, questions = excluded.questions",
        params![
            project_id,
            form.is_open,
            form.is_public,
            random_token(),
            form.intro.trim(),
            json!(form.questions).to_string()
        ],
    )?;
    let who = match (form.is_open, form.is_public) {
        (false, _) => "nobody",
        (true, false) => "anyone with an account",
        (true, true) => "anyone with its address",
    };
    if before != Some((form.is_open, form.is_public)) {
        let project = audit::project_name(&db, project_id)?;
        audit::note(&db, user.id, Kind::Access, format!("let {who} use the request form of {project}"))?;
    }
    Ok(Json(json!({ "ok": true })))
}

/// Gives the form a new address, so that the old one stops working.
pub async fn change_address(State(app): State<App>, user: User, Path(project_id): Path<i64>) -> Result<Json<Value>> {
    let db = app.db();
    require_role(&db, &user, project_id, Role::Admin)?;
    db.execute("UPDATE request_forms SET token = ? WHERE project_id = ?", params![random_token(), project_id])?;
    Ok(Json(json!({ "ok": true })))
}

// What people who ask for work use

struct OpenForm {
    project_id: i64,
    project_name: String,
    is_public: bool,
    intro: String,
    questions: Vec<Question>,
}

/// Finds an open form by its address, and checks the person can use it.
fn open_form(db: &Connection, visitor: &Visitor, token: &str) -> Result<OpenForm> {
    let (form, questions) = db
        .query_row(
            "SELECT projects.id, name, is_public, intro, questions
             FROM request_forms JOIN projects ON projects.id = project_id
             WHERE token = ? AND is_open AND archived_at IS NULL AND deleted_at IS NULL",
            [token],
            |row| {
                let form = OpenForm {
                    project_id: row.get(0)?,
                    project_name: row.get(1)?,
                    is_public: row.get(2)?,
                    intro: row.get(3)?,
                    questions: Vec::new(),
                };
                Ok((form, Value::String(row.get(4)?)))
            },
        )
        .optional()?
        .ok_or_else(|| not_found("That form"))?;
    if !form.is_public && visitor.0.is_none() {
        return Err(unauthorised("Please sign in."));
    }
    Ok(OpenForm { questions: questions_in(&questions)?, ..form })
}

const PROGRESS: &str = "
    SELECT requests.token, requests.title, requests.created_at, status, reason, projects.name AS project_name,
           states.name AS state_name, states.category
    FROM requests JOIN projects ON projects.id = requests.project_id
    LEFT JOIN live_items AS items ON items.id = item_id LEFT JOIN states ON states.id = items.state_id";

pub async fn show(State(app): State<App>, visitor: Visitor, Path(token): Path<String>) -> Result<Json<Value>> {
    let db = app.read();
    let form = open_form(&db, &visitor, &token)?;
    let (name, yours) = match &visitor.0 {
        None => (None, Vec::new()),
        Some(user) => {
            let yours = format!(
                "{PROGRESS} WHERE requests.user_id = ? AND requests.project_id = ? ORDER BY requests.id DESC LIMIT 50"
            );
            let name: Option<String> = db::value(&db, "SELECT name FROM users WHERE id = ?", [user.id])?;
            (name, db::rows(&db, &yours, [user.id, form.project_id])?)
        }
    };
    Ok(Json(json!({
        "project_name": form.project_name,
        "intro": form.intro,
        "questions": form.questions,
        // Empty for someone who hasn't signed in, who has to say who they are.
        "your_name": name,
        "yours": yours,
    })))
}

#[derive(Deserialize)]
pub struct NewRequest {
    title: String,
    #[serde(default)]
    details: String,
    /// One for each question, in order.
    #[serde(default)]
    answers: Vec<String>,
    #[serde(default)]
    needed_by: Value,
    #[serde(default)]
    name: String,
    #[serde(default)]
    contact: String,
}

pub async fn ask(
    State(app): State<App>,
    visitor: Visitor,
    Path(token): Path<String>,
    Json(new): Json<NewRequest>,
) -> Result<Json<Value>> {
    let title = required_text(&new.title, "What you need", 300)?;
    let needed_by = optional_date(&new.needed_by)?;
    let db = app.db();
    let form = open_form(&db, &visitor, &token)?;
    let is_too_long = |text: &String| text.chars().count() > LONGEST_TEXT;
    if is_too_long(&new.details) || new.answers.iter().any(is_too_long) {
        return Err(invalid(format!("Keep each answer under {LONGEST_TEXT} characters.")));
    }
    let mut answers = Vec::new();
    for (index, question) in form.questions.iter().enumerate() {
        let answer = new.answers.get(index).map_or("", |answer| answer.trim());
        if answer.is_empty() && question.is_needed {
            return Err(invalid(format!("Please answer “{}”", question.text)));
        }
        if !answer.is_empty() {
            answers.push(json!({ "question": question.text, "answer": answer }));
        }
    }
    let (name, contact) = match &visitor.0 {
        Some(user) => db.query_row("SELECT name, email FROM users WHERE id = ?", [user.id], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?,
        None => (required_text(&new.name, "Your name", 100)?, required_text(&new.contact, "How to reach you", 200)?),
    };
    let count = |more: &str| -> Result<i64> {
        let sql = format!("SELECT count(*) FROM requests WHERE project_id = ? AND {more}");
        Ok(db::value(&db, &sql, [form.project_id])?.unwrap_or_default())
    };
    let an_hour_ago = "user_id IS NULL AND created_at > strftime('%Y-%m-%dT%H:%M:%SZ', 'now', '-1 hour')";
    if count("status = 'waiting'")? >= MOST_WAITING
        || (visitor.0.is_none() && count(an_hour_ago)? >= MOST_FROM_STRANGERS_AN_HOUR)
    {
        return Err(too_busy("This form has had a lot of requests. Please try again later."));
    }
    let token = random_token();
    db.execute(
        &format!(
            "INSERT INTO requests (project_id, token, title, details, answers, needed_by, name, contact, user_id, created_at)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, {})",
            db::NOW
        ),
        params![
            form.project_id,
            token,
            title,
            new.details.trim(),
            json!(answers).to_string(),
            needed_by,
            name,
            contact,
            visitor.0.map(|user| user.id)
        ],
    )?;
    Ok(Json(json!({ "token": token })))
}

/// How a request is going, for anyone who has its address.
pub async fn progress(State(app): State<App>, Path(token): Path<String>) -> Result<Json<Value>> {
    let found = db::row(&app.read(), &format!("{PROGRESS} WHERE requests.token = ?"), [token])?;
    Ok(Json(found.ok_or_else(|| not_found("That request"))?))
}

// What people in the project use

/// Every request that is waiting, and the last hundred that were decided.
pub async fn list(State(app): State<App>, user: User, Path(project_id): Path<i64>) -> Result<Json<Vec<Value>>> {
    let db = app.read();
    require_role(&db, &user, project_id, Role::Member)?;
    let mut requests = db::rows(
        &db,
        "SELECT requests.id, requests.title, details, answers, needed_by, requests.name, contact, requests.created_at,
                status, reason, decided_at, users.name AS decided_by_name, projects.key || '-' || items.number AS item_key
         FROM requests LEFT JOIN users ON users.id = decided_by LEFT JOIN live_items AS items ON items.id = item_id
         LEFT JOIN projects ON projects.id = items.project_id
         WHERE requests.project_id = ?1 AND (status = 'waiting' OR requests.id IN (
             SELECT id FROM requests WHERE project_id = ?1 AND status <> 'waiting' ORDER BY decided_at DESC LIMIT 100))
         ORDER BY status <> 'waiting', decided_at DESC, requests.id",
        [project_id],
    )?;
    for request in &mut requests {
        request["answers"] = serde_json::from_str(request["answers"].as_str().unwrap_or_default()).map_err(internal)?;
    }
    Ok(Json(requests))
}

pub fn count_waiting(db: &Connection, project_id: i64) -> Result<i64> {
    let sql = "SELECT count(*) FROM requests WHERE project_id = ? AND status = 'waiting'";
    Ok(db::value(db, sql, [project_id])?.unwrap_or_default())
}

/// Finds a request that is waiting, and checks the person can decide about it.
fn waiting(db: &Connection, user: &User, id: i64) -> Result<Value> {
    let request = db::row(db, "SELECT * FROM requests WHERE id = ?", [id])?.ok_or_else(|| not_found("That request"))?;
    require_role(db, user, request["project_id"].as_i64().unwrap_or_default(), Role::Member)?;
    if request["status"] != "waiting" {
        return Err(conflict("Someone has already decided about this request."));
    }
    Ok(request)
}

fn decide(db: &Connection, user: &User, id: i64, status: &str, reason: &str, item_id: Option<i64>) -> Result<()> {
    db.execute(
        &format!(
            "UPDATE requests SET status = ?, reason = ?, item_id = ?, decided_by = ?, decided_at = {} WHERE id = ?",
            db::NOW
        ),
        params![status, reason, item_id, user.id, id],
    )?;
    Ok(())
}

/// Turns a request into a work item. The body holds any fields to set on it, such as its type,
/// and perhaps the `template_id` of a template.
pub async fn accept(
    State(app): State<App>,
    user: User,
    Path(id): Path<i64>,
    Json(mut fields): Json<Map<String, Value>>,
) -> Result<Json<Value>> {
    let mut db = app.db();
    let tx = db.transaction()?;
    let request = waiting(&tx, &user, id)?;
    let project_id = request["project_id"].as_i64().unwrap_or_default();
    let text = |name: &str| request[name].as_str().unwrap_or_default();

    let answers: Vec<Value> = serde_json::from_str(text("answers")).map_err(internal)?;
    let answers = answers.iter().map(|answer| {
        format!("**{}**\n\n{}", answer["question"].as_str().unwrap_or(""), answer["answer"].as_str().unwrap_or(""))
    });
    let day = text("created_at").get(..10).and_then(|day| day.parse::<NaiveDate>().ok());
    let day = day.map(|day| format!(" on {}", day.format("%-d %B %Y"))).unwrap_or_default();
    let asked = format!("Asked for by {} ({}){day}.", text("name"), text("contact"));
    let parts: Vec<String> = std::iter::once(text("details").to_owned())
        .chain(answers)
        .chain(std::iter::once(asked))
        .filter(|part| !part.is_empty())
        .collect();

    let template_id = fields.remove("template_id").filter(|id| !id.is_null());
    fields.insert("title".into(), request["title"].clone());
    fields.insert("description".into(), json!(parts.join("\n\n")));
    fields.entry("due_date").or_insert_with(|| request["needed_by"].clone());
    if let Some(template_id) = template_id {
        fields = templates::fill_in(&tx, project_id, &template_id, fields)?;
    }
    fields.remove("title");
    let item = items::insert(&tx, &user, project_id, text("title"), fields)?;
    decide(&tx, &user, id, "accepted", "", Some(item))?;
    let key: Option<String> = db::value(
        &tx,
        "SELECT key || '-' || number FROM items JOIN projects ON projects.id = project_id WHERE items.id = ?",
        [item],
    )?;
    tx.commit()?;
    Ok(Json(json!({ "item_key": key })))
}

#[derive(Deserialize)]
pub struct Refusal {
    #[serde(default)]
    reason: String,
}

pub async fn decline(
    State(app): State<App>,
    user: User,
    Path(id): Path<i64>,
    Json(refusal): Json<Refusal>,
) -> Result<Json<Value>> {
    if refusal.reason.chars().count() > 2000 {
        return Err(invalid("Keep the reason under 2000 characters."));
    }
    let db = app.db();
    waiting(&db, &user, id)?;
    decide(&db, &user, id, "declined", refusal.reason.trim(), None)?;
    Ok(Json(json!({ "ok": true })))
}
