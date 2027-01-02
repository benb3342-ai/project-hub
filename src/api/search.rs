//! One search across the work items, wiki pages and comments in every project a person can open.

use axum::Json;
use axum::extract::{Query, State};
use rusqlite::{Connection, params_from_iter, types};
use serde::Deserialize;
use serde_json::{Value, json};

use super::types::{BUILT_IN, LOOK};
use crate::auth::User;
use crate::error::Result;
use crate::{App, db};

/// How many of each kind to show. Adding a word is quicker than reading further.
const LIMIT: usize = 20;
const MAX_WORDS: usize = 10;
/// How much of a long text to show around the word that was found, in characters.
const BEFORE: usize = 40;
const AFTER: usize = 140;

#[derive(Deserialize)]
pub struct Search {
    #[serde(default)]
    q: String,
    /// The only built-in type of work to find, such as "epic".
    #[serde(default, rename = "type")]
    item_type: String,
}

pub async fn search(State(app): State<App>, user: User, Query(search): Query<Search>) -> Result<Json<Value>> {
    // SQLite's lower() only changes A to Z, so do the same here.
    let words: Vec<String> =
        search.q.split_whitespace().take(MAX_WORDS).map(|word| word.to_ascii_lowercase()).collect();
    if words.is_empty() {
        let nothing = json!({ "items": [], "pages": [], "comments": [], "page_comments": [], "has_more": false });
        return Ok(Json(nothing));
    }
    let find = Finder { db: &app.read(), user: &user, words: &words, typed: search.q.trim() };

    let own_fields = |text: &str| {
        format!(
            "coalesce((SELECT ' ' || group_concat({text}, ', ') FROM field_texts
                       WHERE item_id = items.id AND kind <> 'checkbox'), '')"
        )
    };
    let checklists = "coalesce((SELECT ' ' || group_concat(text, ', ') FROM checklist_lines
                       WHERE item_id = items.id), '')";
    let old_keys = "coalesce((SELECT ' ' || group_concat(projects.key || '-' || number, ' ') FROM old_numbers
                       JOIN projects ON projects.id = project_id WHERE item_id = items.id), '')";
    let only_type = match BUILT_IN.iter().find(|name| **name == search.item_type) {
        Some(name) => format!(" AND items.type = '{name}'"),
        None => String::new(),
    };
    let mut items = find.rows(
        &format!(
            "projects.key || '-' || number || {old_keys} || ' ' || items.title || ' ' || items.description || {} || {checklists}",
            own_fields("text")
        ),
        "items.title",
        &format!(
            "SELECT items.id, projects.key || '-' || number AS key, items.title, type, {LOOK}, items.description || {} || {checklists} AS text,
                states.name AS state_name, projects.name AS project_name
         FROM live_items AS items JOIN projects ON projects.id = items.project_id JOIN states ON states.id = state_id{only_type}",
            own_fields("name || ': ' || text")
        ),
        "projects.key || '-' || number = upper(?3) DESC, TITLE_MATCHES DESC, items.updated_at DESC",
    )?;
    let mut pages = find.rows(
        "pages.title || ' ' || pages.body",
        "pages.title",
        "SELECT pages.id, pages.title, pages.body AS text, projects.key AS project_key, projects.name AS project_name
         FROM live_pages AS pages JOIN projects ON projects.id = pages.project_id",
        "TITLE_MATCHES DESC, pages.updated_at DESC",
    )?;
    let mut comments = find.rows(
        "comments.body",
        "comments.body",
        &format!(
            "SELECT comments.id, comments.body AS text, comments.created_at, users.name AS user_name,
                projects.key || '-' || number AS key, items.title, type, {LOOK}, projects.name AS project_name
         FROM live_comments AS comments JOIN users ON users.id = comments.user_id
         JOIN live_items AS items ON items.id = comments.item_id JOIN projects ON projects.id = items.project_id"
        ),
        "comments.id DESC",
    )?;
    let mut page_comments = find.rows(
        "comments.body",
        "comments.body",
        "SELECT comments.id, comments.body AS text, comments.created_at, users.name AS user_name, pages.title,
                pages.id AS page_id, projects.key AS project_key, projects.name AS project_name
         FROM live_page_comments AS comments JOIN users ON users.id = comments.user_id
         JOIN live_pages AS pages ON pages.id = comments.page_id JOIN projects ON projects.id = pages.project_id",
        "comments.id DESC",
    )?;

    let mut has_more = false;
    for found in [&mut items, &mut pages, &mut comments, &mut page_comments] {
        has_more |= found.len() > LIMIT;
        found.truncate(LIMIT);
    }
    Ok(Json(json!({
        "items": items, "pages": pages, "comments": comments, "page_comments": page_comments, "has_more": has_more,
    })))
}

struct Finder<'a> {
    db: &'a Connection,
    user: &'a User,
    words: &'a [String],
    typed: &'a str,
}

impl Finder<'_> {
    /// Finds rows where `text` contains every word, in any order. `order` can use
    /// TITLE_MATCHES, which is true when the title alone has them all.
    fn rows(&self, text: &str, title: &str, select: &str, order: &str) -> Result<Vec<Value>> {
        // instr() treats what was typed as plain text, so % and _ need no special care.
        let has_all = |text: &str| {
            let checks: Vec<String> =
                (0..self.words.len()).map(|index| format!("instr(lower({text}), ?{})", index + 4)).collect();
            format!("({})", checks.join(" AND "))
        };
        let sql = format!(
            "{select} WHERE (?2 OR projects.id IN (SELECT project_id FROM memberships WHERE user_id = ?1))
               AND ?3 = ?3 AND {} ORDER BY {} LIMIT {}",
            has_all(text),
            order.replace("TITLE_MATCHES", &has_all(title)),
            LIMIT + 1
        );
        let mut values: Vec<types::Value> =
            vec![self.user.id.into(), self.user.is_admin.into(), self.typed.to_owned().into()];
        values.extend(self.words.iter().map(|word| word.clone().into()));
        let mut found = db::rows(self.db, &sql, params_from_iter(values))?;
        for row in &mut found {
            row["text"] = json!(excerpt(row["text"].as_str().unwrap_or_default(), self.words));
        }
        Ok(found)
    }
}

/// The part of a text around the first of the words, or nothing if none of them is in it.
fn excerpt(text: &str, words: &[String]) -> String {
    let lower = text.to_ascii_lowercase();
    let Some(found) = words.iter().filter_map(|word| lower.find(word.as_str())).min() else {
        return String::new();
    };
    let start = text[..found].char_indices().rev().nth(BEFORE - 1).map_or(0, |(index, _)| index);
    let end = text[found..].char_indices().nth(AFTER).map_or(text.len(), |(index, _)| found + index);
    let middle = text[start..end].split_whitespace().collect::<Vec<_>>().join(" ");
    let before = if start > 0 { "…" } else { "" };
    let after = if end < text.len() { "…" } else { "" };
    format!("{before}{middle}{after}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn excerpts_surround_the_first_word_found() {
        let words = ["rack".to_owned(), "é".to_owned()];
        assert_eq!(excerpt("Fit the\n\nRACK today", &words), "Fit the RACK today");
        assert_eq!(excerpt("Nothing here", &words), "");
        let long = format!("{}rack{}", "é ".repeat(100), " ü".repeat(200));
        let found = excerpt(&long, &["rack".to_owned()]);
        assert!(found.starts_with("…é") && found.contains("rack") && found.ends_with("ü…"), "{found}");
    }
}
