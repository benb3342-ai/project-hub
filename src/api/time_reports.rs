//! Time reports: recorded hours added up by person, project, skill and more, across the projects someone can open.

use std::collections::BTreeMap;

use axum::Json;
use axum::extract::{Query, State};
use axum::response::IntoResponse;
use rusqlite::{Connection, params};
use serde::Deserialize;
use serde_json::{Value, json};

use super::export::{csv_file, name_type};
use crate::auth::User;
use crate::calendar::parse_date;
use crate::error::{Result, invalid};
use crate::{App, db};

/// What hours can be added up by: its name, the heading it has in a file, and how to work out
/// something to sort by and something to show.
const GROUPS: [(&str, &str, &str, &str); 8] = [
    ("person", "Person", "lower(users.name) || ' ' || users.id", "users.name"),
    ("project", "Project", "lower(projects.name) || ' ' || projects.id", "projects.name"),
    (
        "skill",
        "Skill needed",
        "iif(skills.id IS NULL, '1', '0' || lower(skills.name))",
        "coalesce(skills.name, 'No skill set')",
    ),
    (
        "item",
        "Work item",
        "printf('%s %09d', projects.key, items.number)",
        "projects.key || '-' || items.number || ' ' || items.title",
    ),
    ("day", "Day", "day", "day"),
    // Going on to Sunday and back six days finds the Monday, whatever the day.
    ("week", "Week starting", "date(day, 'weekday 0', '-6 days')", "date(day, 'weekday 0', '-6 days')"),
    ("kind", "Kind of time", "CAST(is_overtime AS TEXT)", "iif(is_overtime, 'Overtime', 'Normal time')"),
    ("month", "Month", "substr(day, 1, 7)", "substr(day, 1, 7)"),
];

/// Recorded time between two days (?3 and ?4) that the person (?1, and ?2 is whether they're an administrator) can
/// see, on everything or only one project (?5) or person (?6), and perhaps only what has been approved (?7).
const ENTRIES: &str = "
    FROM time_entries
    JOIN users ON users.id = time_entries.user_id
    JOIN live_items AS items ON items.id = time_entries.item_id
    JOIN projects ON projects.id = items.project_id
    LEFT JOIN skills ON skills.id = items.skill_id
    WHERE (?2 OR projects.id IN (SELECT project_id FROM memberships WHERE memberships.user_id = ?1))
      AND day BETWEEN ?3 AND ?4 AND (?5 IS NULL OR projects.id = ?5) AND (?6 IS NULL OR users.id = ?6)
      AND (NOT ?7 OR EXISTS (SELECT 1 FROM sent_weeks WHERE sent_weeks.user_id = users.id AND status = 'approved'
                             AND monday = date(day, 'weekday 0', '-6 days')))";

#[derive(Deserialize)]
pub struct Question {
    from: String,
    to: String,
    project_id: Option<i64>,
    user_id: Option<i64>,
    /// Leave out time in weeks that nobody has approved.
    #[serde(default)]
    is_approved: bool,
    rows: Option<String>,
    /// Leave out for only a total.
    columns: Option<String>,
}

type Group = (&'static str, &'static str, &'static str, &'static str);

fn group(name: &str) -> Result<Group> {
    GROUPS.into_iter().find(|group| group.0 == name).ok_or_else(|| invalid("Choose what to add the hours up by."))
}

/// A report's headings across the top, and its rows with their hours under each one.
struct Report {
    heading: &'static str,
    /// What sorts each column, and what it is called.
    columns: BTreeMap<String, String>,
    rows: BTreeMap<String, Row>,
}

#[derive(Default)]
struct Row {
    name: String,
    hours: f64,
    /// By the same keys as the columns.
    cells: BTreeMap<String, f64>,
}

impl Question {
    fn check(&self) -> Result<()> {
        match (parse_date(&self.from), parse_date(&self.to)) {
            (Some(from), Some(to)) if from <= to => Ok(()),
            (Some(_), Some(_)) => Err(invalid("The first day must be before the last.")),
            _ => Err(invalid("Choose the first and last day.")),
        }
    }

    fn answer(&self, db: &Connection, user: &User) -> Result<Report> {
        self.check()?;
        let rows = group(self.rows.as_deref().unwrap_or("person"))?;
        let columns = self.columns.as_deref().filter(|name| !name.is_empty()).map(group).transpose()?;
        let (column_key, column_name) = columns.map_or(("''", "''"), |(_, _, key, name)| (key, name));
        let sql = format!(
            "SELECT {}, {}, {column_key}, {column_name}, sum(time_entries.hours) {ENTRIES} GROUP BY 1, 3",
            rows.2, rows.3
        );
        let mut report = Report { heading: rows.1, columns: BTreeMap::new(), rows: BTreeMap::new() };
        let mut statement = db.prepare(&sql)?;
        let mut found = statement.query(params![
            user.id,
            user.is_admin,
            self.from,
            self.to,
            self.project_id,
            self.user_id,
            self.is_approved
        ])?;
        while let Some(entry) = found.next()? {
            let (column, hours): (String, f64) = (entry.get(2)?, entry.get(4)?);
            let row = report.rows.entry(entry.get(0)?).or_default();
            row.name = entry.get(1)?;
            row.hours += hours;
            if columns.is_some() {
                row.cells.insert(column.clone(), hours);
                report.columns.insert(column, entry.get(3)?);
            }
        }
        Ok(report)
    }
}

pub async fn get(State(app): State<App>, user: User, Query(question): Query<Question>) -> Result<Json<Value>> {
    let report = question.answer(&app.read(), &user)?;
    let columns: Vec<&String> = report.columns.keys().collect();
    let rows = report.rows.iter().map(|(key, row)| {
        let cells: Vec<Option<&f64>> = columns.iter().map(|column| row.cells.get(*column)).collect();
        json!({ "key": key, "name": row.name, "hours": row.hours, "cells": cells })
    });
    Ok(Json(json!({
        "rows": rows.collect::<Vec<_>>(),
        "columns": report.columns.values().collect::<Vec<_>>(),
    })))
}

/// The same report as a file.
pub async fn export(State(app): State<App>, user: User, Query(question): Query<Question>) -> Result<impl IntoResponse> {
    let report = question.answer(&app.read(), &user)?;
    // A column could be called anything, so give each one a name of ours to go by.
    let codes: Vec<String> = (0..report.columns.len()).map(|index| format!("column {index}")).collect();
    let mut columns = vec![(report.heading, "name")];
    columns.extend(report.columns.values().zip(&codes).map(|(name, code)| (name.as_str(), code.as_str())));
    columns.push((if codes.is_empty() { "Hours" } else { "Total hours" }, "hours"));
    let rows: Vec<Value> = report
        .rows
        .values()
        .map(|row| {
            let mut line = json!({ "name": row.name, "hours": row.hours });
            for (column, code) in report.columns.keys().zip(&codes) {
                line[code] = json!(row.cells.get(column));
            }
            line
        })
        .collect();
    Ok(csv_file(&format!("Time {} to {}", question.from, question.to), &columns, &rows))
}

/// Every entry that the report adds up, one on each line.
pub async fn export_entries(
    State(app): State<App>,
    user: User,
    Query(question): Query<Question>,
) -> Result<impl IntoResponse> {
    question.check()?;
    let mut rows = db::rows(
        &app.read(),
        &format!(
            "SELECT day, users.name AS person, time_entries.hours, iif(is_overtime, 'Yes', '') AS overtime, note, projects.name AS project,
                    projects.key || '-' || items.number AS key, items.title, items.type,
                    (SELECT name FROM work_types WHERE id = items.work_type_id) AS type_name, skills.name AS skill
             {ENTRIES} ORDER BY day, users.name COLLATE NOCASE, time_entries.id"
        ),
        params![user.id, user.is_admin, question.from, question.to, question.project_id, question.user_id, question.is_approved],
    )?;
    rows.iter_mut().for_each(name_type);
    let columns = [
        ("Day", "day"),
        ("Person", "person"),
        ("Hours", "hours"),
        ("Overtime", "overtime"),
        ("Note", "note"),
        ("Project", "project"),
        ("Number", "key"),
        ("Title", "title"),
        ("Type", "type"),
        ("Skill needed", "skill"),
    ];
    Ok(csv_file(&format!("Recorded time {} to {}", question.from, question.to), &columns, &rows))
}

/// Everyone who has recorded time that the person can see, to choose from.
pub async fn people(State(app): State<App>, user: User) -> Result<Json<Vec<Value>>> {
    let sql = format!("SELECT DISTINCT users.id, users.name {ENTRIES} ORDER BY users.name COLLATE NOCASE");
    let anyone = params![user.id, user.is_admin, "", "9999", None::<i64>, None::<i64>, false];
    Ok(Json(db::rows(&app.read(), &sql, anyone)?))
}
