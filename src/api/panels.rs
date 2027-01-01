//! A project's dashboard: the panels on it, in order. The web interface draws what each one shows.

use axum::Json;
use axum::extract::{Path, State};
use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::types::check_word;
use crate::auth::{Role, User, require_role};
use crate::error::{Result, conflict, internal, invalid, not_found};
use crate::{App, db};

const KINDS: [&str; 8] = ["numbers", "count", "list", "milestones", "burndown", "velocity", "flow", "times"];
const GROUPS: [&str; 4] = ["state", "person", "type", "priority"];
const LISTS: [&str; 6] = ["overdue", "due_soon", "blocked", "mine", "finished", "view"];
const MEASURES: [&str; 2] = ["cycle", "lead"];
const PERIODS: [i64; 4] = [30, 90, 180, 365];
const LONGEST_TITLE: usize = 100;
const MOST_PANELS: i64 = 30;

/// What every dashboard starts with: each panel's kind, whether it is wide, and its settings.
/// Projects made before version 1.16 were given the same by `16-dashboards-and-flow.sql`.
const FIRST_PANELS: [(&str, bool, &str); 5] = [
    ("numbers", true, "{}"),
    ("flow", false, "{}"),
    ("times", false, "{}"),
    ("count", false, r#"{"group":"state"}"#),
    ("list", false, r#"{"list":"overdue"}"#),
];

/// The choices for a panel. Each kind uses some of these, and has a usual choice for any left out.
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Settings {
    /// Leave out for every team, or the first one for charts of a single team.
    #[serde(skip_serializing_if = "Option::is_none")]
    team_id: Option<i64>,
    /// How far back a chart goes.
    #[serde(skip_serializing_if = "Option::is_none")]
    days: Option<i64>,
    /// What to count work by.
    #[serde(skip_serializing_if = "Option::is_none")]
    group: Option<String>,
    /// Which work to list. "view" shows the saved view in `view_id`.
    #[serde(skip_serializing_if = "Option::is_none")]
    list: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    view_id: Option<i64>,
    /// Whether to time work from when it was started ("cycle") or asked for ("lead").
    #[serde(skip_serializing_if = "Option::is_none")]
    measure: Option<String>,
}

/// Everything about a panel that people choose.
#[derive(Deserialize)]
pub struct Panel {
    kind: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    is_wide: bool,
    settings: Settings,
}

impl Panel {
    /// Checks the choices, and returns the title and settings as they are stored.
    fn checked(&self, db: &Connection, project_id: i64) -> Result<(String, String)> {
        let Settings { team_id, days, group, list, view_id, measure } = &self.settings;
        check_word(&self.kind, &KINDS, "a kind of panel")?;
        for (word, allowed, what) in [
            (group, &GROUPS[..], "a way to count work"),
            (list, &LISTS[..], "a list of work"),
            (measure, &MEASURES[..], "a way to time work"),
        ] {
            if let Some(word) = word {
                check_word(word, allowed, what)?;
            }
        }
        if days.is_some_and(|days| !PERIODS.contains(&days)) {
            return Err(invalid("Choose 30, 90, 180 or 365 days."));
        }
        if let Some(team) = team_id
            && !db::exists(db, "SELECT 1 FROM teams WHERE id = ? AND project_id = ?", [team, &project_id])?
        {
            return Err(invalid("That team isn't in this project."));
        }
        // Everyone sees the same dashboard, so it can't show someone's private view.
        if let Some(view) = view_id
            && !db::exists(
                db,
                "SELECT 1 FROM views WHERE id = ? AND project_id = ? AND is_shared",
                [view, &project_id],
            )?
        {
            return Err(invalid("Choose a view that is shared with the project."));
        }
        if list.as_deref() == Some("view") && view_id.is_none() {
            return Err(invalid("Choose which view to show."));
        }
        let title = self.title.trim();
        if title.chars().count() > LONGEST_TITLE {
            return Err(invalid(format!("The title can be at most {LONGEST_TITLE} characters.")));
        }
        Ok((title.to_owned(), serde_json::to_string(&self.settings).map_err(internal)?))
    }
}

pub fn panels_of(db: &Connection, project_id: i64) -> Result<Vec<Value>> {
    let sql = "SELECT id, kind, title, is_wide, settings FROM panels WHERE project_id = ? ORDER BY position, id";
    let mut panels = db::rows(db, sql, [project_id])?;
    for panel in &mut panels {
        panel["settings"] = serde_json::from_str(panel["settings"].as_str().unwrap_or_default()).map_err(internal)?;
    }
    Ok(panels)
}

/// Gives a new project its dashboard.
pub fn add_first(db: &Connection, project_id: i64) -> Result<()> {
    for (position, (kind, is_wide, settings)) in FIRST_PANELS.iter().enumerate() {
        db.execute(
            "INSERT INTO panels (project_id, kind, is_wide, settings, position) VALUES (?, ?, ?, ?, ?)",
            params![project_id, kind, is_wide, settings, position as i64],
        )?;
    }
    Ok(())
}

/// Checks the person may change a panel, and returns its project.
fn require_change(db: &Connection, user: &User, id: i64) -> Result<i64> {
    let project_id = db::value(db, "SELECT project_id FROM panels WHERE id = ?", [id])?;
    let project_id = project_id.ok_or_else(|| not_found("That panel"))?;
    require_role(db, user, project_id, Role::Member)?;
    Ok(project_id)
}

pub async fn create(
    State(app): State<App>,
    user: User,
    Path(project_id): Path<i64>,
    Json(panel): Json<Panel>,
) -> Result<Json<Value>> {
    let db = app.db();
    require_role(&db, &user, project_id, Role::Member)?;
    let (title, settings) = panel.checked(&db, project_id)?;
    let count: Option<i64> = db::value(&db, "SELECT count(*) FROM panels WHERE project_id = ?", [project_id])?;
    if count >= Some(MOST_PANELS) {
        return Err(conflict(format!("A dashboard can have at most {MOST_PANELS} panels.")));
    }
    db.execute(
        "INSERT INTO panels (project_id, kind, title, is_wide, settings, position)
         VALUES (?1, ?2, ?3, ?4, ?5, (SELECT coalesce(max(position), 0) + 1 FROM panels WHERE project_id = ?1))",
        params![project_id, panel.kind, title, panel.is_wide, settings],
    )?;
    Ok(Json(json!({ "id": db.last_insert_rowid() })))
}

pub async fn update(
    State(app): State<App>,
    user: User,
    Path(id): Path<i64>,
    Json(panel): Json<Panel>,
) -> Result<Json<Value>> {
    let db = app.db();
    let project_id = require_change(&db, &user, id)?;
    let (title, settings) = panel.checked(&db, project_id)?;
    db.execute(
        "UPDATE panels SET kind = ?, title = ?, is_wide = ?, settings = ? WHERE id = ?",
        params![panel.kind, title, panel.is_wide, settings, id],
    )?;
    Ok(Json(json!({ "ok": true })))
}

pub async fn delete(State(app): State<App>, user: User, Path(id): Path<i64>) -> Result<Json<Value>> {
    let db = app.db();
    require_change(&db, &user, id)?;
    db.execute("DELETE FROM panels WHERE id = ?", [id])?;
    Ok(Json(json!({ "ok": true })))
}

#[derive(Deserialize)]
pub struct Move {
    /// The panel to put it in front of, or nothing for the end.
    before_id: Option<i64>,
}

pub async fn move_panel(
    State(app): State<App>,
    user: User,
    Path(id): Path<i64>,
    Json(Move { before_id }): Json<Move>,
) -> Result<Json<Value>> {
    let mut db = app.db();
    let tx = db.transaction()?;
    let project_id = require_change(&tx, &user, id)?;
    let mut order: Vec<i64> = tx
        .prepare("SELECT id FROM panels WHERE project_id = ? AND id <> ? ORDER BY position, id")?
        .query_map([project_id, id], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    // Someone else may have just removed the one in front.
    let index = order.iter().position(|&other| Some(other) == before_id).unwrap_or(order.len());
    order.insert(index, id);
    for (position, id) in order.iter().enumerate() {
        tx.execute("UPDATE panels SET position = ? WHERE id = ?", [position as i64, *id])?;
    }
    tx.commit()?;
    Ok(Json(json!({ "ok": true })))
}
