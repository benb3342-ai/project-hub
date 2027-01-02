//! Who follows what, and what lands in each person's inbox.
//!
//! People follow a work item or page once they create it, are assigned it, comment on it,
//! edit it (pages only) or are mentioned in it. They can also choose to follow or stop.
//! Nobody is told about things they did themselves, or about work that is imported from a file.

use std::collections::BTreeSet;
use std::time::Duration;

use rusqlite::{Connection, params};
use serde_json::Value;

use crate::error::Result;
use crate::mentions::mentioned_people;
use crate::{App, db};

/// How many days ahead people are told that their work is due. It covers a weekend.
const DAYS_BEFORE_DUE: i64 = 3;
/// Read notifications are deleted after this long.
const DAYS_TO_KEEP: i64 = 90;

/// Something people can follow.
#[derive(Clone, Copy)]
pub enum Subject {
    Item(i64),
    Page(i64),
}

impl Subject {
    pub fn id(self) -> i64 {
        match self {
            Subject::Item(id) | Subject::Page(id) => id,
        }
    }

    /// The column that names it in `followers` and `notifications`.
    pub fn column(self) -> &'static str {
        match self {
            Subject::Item(_) => "item_id",
            Subject::Page(_) => "page_id",
        }
    }

    /// The column of `notifications` that names a comment on it.
    fn comment_column(self) -> &'static str {
        match self {
            Subject::Item(_) => "comment_id",
            Subject::Page(_) => "page_comment_id",
        }
    }

    fn table(self) -> &'static str {
        match self {
            Subject::Item(_) => "items",
            Subject::Page(_) => "pages",
        }
    }
}

/// Follows something because the person got involved, unless they had chosen to stop.
pub fn follow_if_new(db: &Connection, subject: Subject, user_id: i64) -> Result<()> {
    let sql = format!("INSERT OR IGNORE INTO followers (user_id, {}) VALUES (?, ?)", subject.column());
    db.prepare_cached(&sql)?.execute([user_id, subject.id()])?;
    Ok(())
}

/// Follows or stops following because the person said so.
pub fn choose_following(db: &Connection, subject: Subject, user_id: i64, is_following: bool) -> Result<()> {
    let column = subject.column();
    db.execute(
        &format!(
            "INSERT INTO followers (user_id, {column}, is_following) VALUES (?, ?, ?)
             ON CONFLICT ({column}, user_id) DO UPDATE SET is_following = excluded.is_following"
        ),
        params![user_id, subject.id(), is_following],
    )?;
    Ok(())
}

/// The people following something who can still open it, as `id` and `name`.
pub fn followers(db: &Connection, subject: Subject) -> Result<Vec<Value>> {
    let (column, table) = (subject.column(), subject.table());
    let sql = format!(
        "SELECT users.id, name FROM followers JOIN users ON users.id = user_id
         WHERE {column} = ?1 AND is_following AND is_active
           AND (is_admin OR EXISTS (SELECT 1 FROM memberships WHERE memberships.user_id = users.id
                                    AND project_id = (SELECT project_id FROM {table} WHERE id = ?1)))
         ORDER BY name COLLATE NOCASE"
    );
    let mut people = db::rows(db, &sql, [subject.id()])?;
    if let Subject::Item(id) = subject {
        let can_see = people_who_see(db, id, people.iter().filter_map(|person| person["id"].as_i64()))?;
        people.retain(|person| person["id"].as_i64().is_some_and(|id| can_see.contains(&id)));
    }
    Ok(people)
}

/// The ones of these people who can see a work item, as far as it being private goes.
pub fn people_who_see(db: &Connection, item_id: i64, people: impl IntoIterator<Item = i64>) -> Result<BTreeSet<i64>> {
    let is_private = db::exists(db, "SELECT 1 FROM items WHERE id = ? AND is_private", [item_id])?;
    let mut found = BTreeSet::new();
    for person in people {
        let sees = || db::exists(db, "SELECT 1 FROM live_items WHERE id = ?", [item_id]);
        if !is_private || db::viewing_as(db, person, sees)? {
            found.insert(person);
        }
    }
    Ok(found)
}

/// What a notification says happened.
#[derive(Clone, Copy)]
struct News {
    kind: &'static str,
    subject: Subject,
    actor_id: i64,
    activity_id: Option<i64>,
    comment_id: Option<i64>,
}

fn tell(db: &Connection, user_id: i64, news: News) -> Result<()> {
    let sql = format!(
        "INSERT OR IGNORE INTO notifications (user_id, kind, {}, actor_id, activity_id, {}, created_at)
         VALUES (?, ?, ?, ?, ?, ?, {})",
        news.subject.column(),
        news.subject.comment_column(),
        db::NOW
    );
    db.prepare_cached(&sql)?.execute(params![
        user_id,
        news.kind,
        news.subject.id(),
        news.actor_id,
        news.activity_id,
        news.comment_id
    ])?;
    Ok(())
}

/// Tells followers, except the people listed.
fn tell_followers(db: &Connection, except: &BTreeSet<i64>, news: News) -> Result<()> {
    for person in followers(db, news.subject)? {
        if let Some(id) = person["id"].as_i64().filter(|id| !except.contains(id)) {
            tell(db, id, news)?;
        }
    }
    Ok(())
}

/// Tells followers about a line that was just added to a work item's history.
pub fn item_changed(db: &Connection, item_id: i64, actor_id: i64, activity_id: i64, field: &str) -> Result<()> {
    let mut except = BTreeSet::from([actor_id]);
    if field == "assignee_id" {
        // The new assignee hears about it from `assigned` instead.
        except.extend(db::value::<Option<i64>>(db, "SELECT assignee_id FROM items WHERE id = ?", [item_id])?.flatten());
    }
    let subject = Subject::Item(item_id);
    let news = News { kind: "changed", subject, actor_id, activity_id: Some(activity_id), comment_id: None };
    tell_followers(db, &except, news)
}

/// Tells everyone about a change that Project Hub made by itself, including the person it was made for.
pub fn item_changed_automatically(db: &Connection, item_id: i64, on_behalf_of: i64, activity_id: i64) -> Result<()> {
    let subject = Subject::Item(item_id);
    let news =
        News { kind: "changed", subject, actor_id: on_behalf_of, activity_id: Some(activity_id), comment_id: None };
    tell_followers(db, &BTreeSet::new(), news)
}

/// Tells followers about an edit, except those who have already heard they are mentioned in it.
pub fn page_changed(db: &Connection, page_id: i64, actor_id: i64, mut told: BTreeSet<i64>) -> Result<()> {
    let subject = Subject::Page(page_id);
    let news = News { kind: "changed", subject, actor_id, activity_id: None, comment_id: None };
    told.insert(actor_id);
    tell_followers(db, &told, news)
}

pub fn assigned(db: &Connection, item_id: i64, actor_id: i64, assignee_id: i64) -> Result<()> {
    let subject = Subject::Item(item_id);
    follow_if_new(db, subject, assignee_id)?;
    if assignee_id != actor_id {
        tell(db, assignee_id, News { kind: "assigned", subject, actor_id, activity_id: None, comment_id: None })?;
    }
    Ok(())
}

/// Tells someone about work that Project Hub made for them by itself. `activity_id` is the line in its
/// history that says what made it.
pub fn assigned_automatically(
    db: &Connection,
    item_id: i64,
    on_behalf_of: i64,
    assignee_id: i64,
    activity_id: i64,
) -> Result<()> {
    let subject = Subject::Item(item_id);
    follow_if_new(db, subject, assignee_id)?;
    let activity_id = Some(activity_id);
    tell(db, assignee_id, News { kind: "assigned", subject, actor_id: on_behalf_of, activity_id, comment_id: None })
}

/// Tells people who are named in some text, and weren't in the version before it.
/// Returns the people it told.
pub fn mentioned(
    db: &Connection,
    subject: Subject,
    actor_id: i64,
    comment_id: Option<i64>,
    before: &str,
    after: &str,
) -> Result<BTreeSet<i64>> {
    if !after.contains('@') {
        return Ok(BTreeSet::new());
    }
    let sql = format!(
        "SELECT users.id, name FROM memberships JOIN users ON users.id = user_id
         WHERE is_active AND project_id = (SELECT project_id FROM {} WHERE id = ?)",
        subject.table()
    );
    let people = db
        .prepare_cached(&sql)?
        .query_map([subject.id()], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<rusqlite::Result<Vec<(i64, String)>>>()?;
    let mut new = &mentioned_people(after, &people) - &mentioned_people(before, &people);
    new.remove(&actor_id);
    if let Subject::Item(id) = subject {
        new = people_who_see(db, id, new)?;
    }
    for &person in &new {
        follow_if_new(db, subject, person)?;
        tell(db, person, News { kind: "mentioned", subject, actor_id, activity_id: None, comment_id })?;
    }
    Ok(new)
}

pub fn commented(db: &Connection, subject: Subject, actor_id: i64, comment_id: i64, body: &str) -> Result<()> {
    follow_if_new(db, subject, actor_id)?;
    let mut except = mentioned(db, subject, actor_id, Some(comment_id), "", body)?;
    except.insert(actor_id);
    let news = News { kind: "commented", subject, actor_id, activity_id: None, comment_id: Some(comment_id) };
    tell_followers(db, &except, news)
}

/// Looks for work that is nearly due, now and then every hour.
pub async fn keep_watching_dates(app: App) {
    loop {
        let app = app.clone();
        let _ = tokio::task::spawn_blocking(move || {
            if let Err(problem) = tell_about_due_dates(&app.db()) {
                eprintln!("error: could not check due dates: {}", problem.message);
            }
        })
        .await;
        tokio::time::sleep(Duration::from_secs(60 * 60)).await;
    }
}

/// Tells people when work assigned to them is nearly due, and clears out what no longer matters.
pub fn tell_about_due_dates(db: &Connection) -> Result<()> {
    db::viewing_as(db, db::ITSELF, || look_for_due_dates(db))
}

fn look_for_due_dates(db: &Connection) -> Result<()> {
    db.execute(
        "DELETE FROM notifications WHERE is_read AND created_at < strftime('%Y-%m-%dT%H:%M:%SZ', 'now', ? || ' days')",
        [-DAYS_TO_KEEP],
    )?;
    // The work may have been finished, moved or given to someone else since.
    db.execute(
        "DELETE FROM notifications WHERE kind = 'due' AND NOT is_read AND NOT EXISTS (
             SELECT 1 FROM live_items AS items JOIN states ON states.id = state_id
             WHERE items.id = item_id AND items.due_date = notifications.due_date
               AND (assignee_id = user_id OR user_id IN (SELECT user_id FROM item_helpers WHERE item_id = items.id))
               AND category NOT IN ('done', 'cancelled')
               AND items.project_id NOT IN (SELECT id FROM projects WHERE archived_at IS NOT NULL))",
        [],
    )?;
    db.execute(
        &format!(
            "INSERT OR IGNORE INTO notifications (user_id, kind, item_id, due_date, created_at)
             SELECT people.user_id, 'due', items.id, due_date, {}
             FROM live_items AS items JOIN states ON states.id = state_id
             JOIN (SELECT id AS item_id, assignee_id AS user_id FROM items WHERE assignee_id IS NOT NULL
                   UNION SELECT item_id, user_id FROM item_helpers) AS people ON people.item_id = items.id
             WHERE category NOT IN ('done', 'cancelled')
               AND due_date BETWEEN date('now') AND date('now', ? || ' days')
               AND items.project_id NOT IN (SELECT id FROM projects WHERE archived_at IS NOT NULL)",
            db::NOW
        ),
        [DAYS_BEFORE_DUE],
    )?;
    Ok(())
}
