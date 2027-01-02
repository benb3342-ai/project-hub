//! Opening the database, upgrading it, and small query helpers.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};

use rusqlite::functions::FunctionFlags;
use rusqlite::types::ValueRef;
use rusqlite::{Connection, OptionalExtension, Params};
use serde_json::{Map, Value, json};

/// Each entry upgrades the database by one version. Only ever add to the end.
const MIGRATIONS: &[&str] = &[
    include_str!("schema/1-core-planning.sql"),
    include_str!("schema/2-wiki-timeline-estimates.sql"),
    include_str!("schema/3-git.sql"),
    include_str!("schema/4-safe.sql"),
    include_str!("schema/5-notifications.sql"),
    include_str!("schema/6-views.sql"),
    include_str!("schema/7-column-limits.sql"),
    include_str!("schema/8-page-files.sql"),
    include_str!("schema/9-bin-and-backups.sql"),
    include_str!("schema/10-fields-and-types.sql"),
    include_str!("schema/11-templates-repeats-links.sql"),
    include_str!("schema/12-checklists-and-moving.sql"),
    include_str!("schema/13-board-cards.sql"),
    include_str!("schema/14-sprint-work.sql"),
    include_str!("schema/15-capacity-and-retrospectives.sql"),
    include_str!("schema/16-dashboards-and-flow.sql"),
    include_str!("schema/17-holidays-and-baselines.sql"),
    include_str!("schema/18-costs-and-ranges.sql"),
    include_str!("schema/19-work-for-milestones.sql"),
    include_str!("schema/20-status-reports.sql"),
    include_str!("schema/21-versions-and-budgets.sql"),
    include_str!("schema/22-page-comments-and-order.sql"),
    include_str!("schema/23-drafts-and-two-step.sql"),
    include_str!("schema/24-rules-and-moves.sql"),
    include_str!("schema/25-requests-and-project-templates.sql"),
    include_str!("schema/26-archived-projects-and-overviews.sql"),
    include_str!("schema/27-build-results.sql"),
    include_str!("schema/28-audit-and-access.sql"),
    include_str!("schema/29-company-accounts-and-email.sql"),
    include_str!("schema/30-helpers-and-reactions.sql"),
    include_str!("schema/31-votes-and-private-work.sql"),
    include_str!("schema/32-poker-and-automatic-sprints.sql"),
    include_str!("schema/33-kinds-of-dependency.sql"),
    include_str!("schema/34-what-if-plans.sql"),
    include_str!("schema/35-rates-timers-and-approval.sql"),
    include_str!("schema/36-releases-modules-and-goals.sql"),
    include_str!("schema/37-roadmap-and-risks.sql"),
];

pub const DATABASE_FILE: &str = "data.db";
pub const FILES_FOLDER: &str = "files";

/// The current time, as every table stores it (UTC, e.g. 2027-01-04T09:30:00Z).
pub const NOW: &str = "strftime('%Y-%m-%dT%H:%M:%SZ', 'now')";

/// Opens the database. If it needs upgrading, a backup goes in the `backups` folder first.
pub fn open(data_dir: &Path, backups: &Path) -> Result<Connection, Box<dyn std::error::Error + Send + Sync>> {
    create_folders(data_dir)?;
    let mut db = Connection::open(data_dir.join(DATABASE_FILE))?;
    db.pragma_update(None, "journal_mode", "WAL")?;
    db.pragma_update(None, "foreign_keys", true)?;
    add_functions(&db)?;
    let version = schema_version(&db)?;
    if version > 0 && version < MIGRATIONS.len() {
        let file = crate::backup::before_upgrade(&db, data_dir, backups)?;
        println!("Upgrading your data. A backup of how it was is in {}", file.display());
    }
    migrate(&mut db)?;
    Ok(db)
}

/// Opens a database that is already up to date, for reading only.
pub fn open_reader(data_dir: &Path) -> rusqlite::Result<Connection> {
    let db = Connection::open(data_dir.join(DATABASE_FILE))?;
    db.pragma_update(None, "query_only", true)?;
    add_functions(&db)?;
    Ok(db)
}

// Who is asking
//
// Some work is private. The view `live_items` leaves out what the viewer can't see, so that no query has to
// remember to. Each time a request takes a connection, `AppState` says who it is for. Nobody in particular
// sees no private work, so forgetting to say hides too much rather than too little.

/// Someone who isn't signed in, or what everyone in a project may see.
pub const NOBODY: i64 = 0;
/// Project Hub itself, which sees everything: for sums, rules and checks that must come out the same for everyone.
pub const ITSELF: i64 = -1;

/// Adds `viewer()`, which the views use, and `view_as(id)`, which changes it and returns who it was before.
pub fn add_functions(db: &Connection) -> rusqlite::Result<()> {
    let flags = FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_INNOCUOUS;
    let viewer = Arc::new(AtomicI64::new(NOBODY));
    let asked = viewer.clone();
    db.create_scalar_function("viewer", 0, flags, move |_| Ok(asked.load(Ordering::Relaxed)))?;
    let flags = FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DIRECTONLY;
    db.create_scalar_function("view_as", 1, flags, move |given| Ok(viewer.swap(given.get(0)?, Ordering::Relaxed)))
}

/// Makes the connection see what someone can see, until the next request takes it. Returns who it was before.
pub fn view_as(db: &Connection, viewer: i64) -> rusqlite::Result<i64> {
    db.prepare_cached("SELECT view_as(?)")?.query_row([viewer], |row| row.get(0))
}

/// Does some work seeing what someone else can see, then goes back.
pub fn viewing_as<T, E: From<rusqlite::Error>>(
    db: &Connection,
    viewer: i64,
    work: impl FnOnce() -> Result<T, E>,
) -> Result<T, E> {
    let before = view_as(db, viewer)?;
    let result = work();
    view_as(db, before)?;
    result
}

/// Whether this is the connection that can only read.
pub fn is_reader(db: &Connection) -> rusqlite::Result<bool> {
    db.query_row("PRAGMA query_only", [], |row| row.get(0))
}

/// Makes the data folder. If it is new, only the account running the server can read it.
pub fn create_folders(data_dir: &Path) -> std::io::Result<()> {
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(data_dir.join(FILES_FOLDER))
}

fn migrate(db: &mut Connection) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let version = schema_version(db)?;
    if version > MIGRATIONS.len() {
        return Err("this data was created by a newer version of Project Hub".into());
    }
    for (index, sql) in MIGRATIONS.iter().enumerate().skip(version) {
        let tx = db.transaction()?;
        tx.execute_batch(sql)?;
        tx.pragma_update(None, "user_version", index as i64 + 1)?;
        tx.commit()?;
    }
    Ok(())
}

pub fn schema_version(db: &Connection) -> rusqlite::Result<usize> {
    db.query_row("PRAGMA user_version", [], |row| row.get::<_, i64>(0)).map(|version| version as usize)
}

/// Runs a query and returns each row as a JSON object keyed by column name.
/// Columns whose names start with `is_` become true or false.
pub fn rows(db: &Connection, sql: &str, params: impl Params) -> rusqlite::Result<Vec<Value>> {
    let mut statement = db.prepare_cached(sql)?;
    let names: Vec<String> = statement.column_names().map(|n| n.to_string()).collect();
    let mut found = statement.query(params)?;
    let mut result = Vec::new();
    while let Some(row) = found.next()? {
        let mut object = Map::new();
        for (index, name) in names.iter().enumerate() {
            let value = match row.get_ref(index)? {
                ValueRef::Integer(number) if name.starts_with("is_") => json!(number != 0),
                ValueRef::Integer(number) => json!(number),
                ValueRef::Real(number) => json!(number),
                ValueRef::Text(text) => json!(String::from_utf8_lossy(text)),
                ValueRef::Null | ValueRef::Blob(_) => Value::Null,
            };
            object.insert(name.clone(), value);
        }
        result.push(Value::Object(object));
    }
    Ok(result)
}

/// Like [`rows`], for a query that finds one row or none.
pub fn row(db: &Connection, sql: &str, params: impl Params) -> rusqlite::Result<Option<Value>> {
    Ok(rows(db, sql, params)?.into_iter().next())
}

/// Reads the first column of the first row, if there is one.
pub fn value<T: rusqlite::types::FromSql>(
    db: &Connection,
    sql: &str,
    params: impl Params,
) -> rusqlite::Result<Option<T>> {
    db.prepare_cached(sql)?.query_row(params, |row| row.get(0)).optional()
}

/// True if the query finds at least one row.
pub fn exists(db: &Connection, sql: &str, params: impl Params) -> rusqlite::Result<bool> {
    db.prepare_cached(sql)?.exists(params)
}
