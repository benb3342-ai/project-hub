//! Backups that are made every night without anyone asking, keeping the last few.

use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::TryLockError;
use std::time::{Duration, SystemTime};

use chrono::{DateTime, Days, NaiveDateTime, NaiveTime, Utc};
use rusqlite::{Connection, params};
use serde_json::{Value, json};

use crate::error::{Result, conflict, internal};
use crate::{App, AppState, backup, db};

/// How the names of these backups are written. Only files named exactly like this are ever
/// deleted, so anything else kept in the folder is safe.
const NAME: &str = "project-hub-%Y-%m-%d-%H%M%S.tar";
/// How long to wait after a failure before trying again.
const RETRY_AFTER: chrono::Duration = chrono::Duration::hours(1);

pub struct Settings {
    /// The time of day in UTC, or nothing if nightly backups are turned off.
    pub time: Option<NaiveTime>,
    pub kept: usize,
    pub tried_at: Option<DateTime<Utc>>,
    /// What went wrong last time, or empty.
    pub problem: String,
}

pub fn parse_time(text: &str) -> Option<NaiveTime> {
    NaiveTime::parse_from_str(text, "%H:%M").ok()
}

pub fn settings(db: &Connection) -> Result<Settings> {
    let read = |name: &str| -> Result<String> {
        Ok(db::value(db, "SELECT value FROM settings WHERE name = ?", [name])?.unwrap_or_default())
    };
    Ok(Settings {
        time: parse_time(&read("backup_time")?),
        kept: read("backups_kept")?.parse().unwrap_or(7),
        tried_at: read("backup_tried_at")?.parse().ok(),
        problem: read("backup_problem")?,
    })
}

pub fn set(db: &Connection, name: &str, value: &str) -> Result<()> {
    db.execute(
        "INSERT INTO settings (name, value) VALUES (?, ?) ON CONFLICT (name) DO UPDATE SET value = excluded.value",
        params![name, value],
    )?;
    Ok(())
}

/// Whether the latest time a backup should have been made has passed without one. A computer that was
/// off at night catches up when it is next turned on.
fn is_due(settings: &Settings, now: DateTime<Utc>) -> bool {
    let Some(time) = settings.time else { return false };
    let Some(tried) = settings.tried_at else { return true };
    let today = now.date_naive().and_time(time).and_utc();
    let latest = if today <= now { today } else { today - Days::new(1) };
    // A time in the future means the clock was wrong before.
    tried < latest || tried > now || (!settings.problem.is_empty() && now - tried >= RETRY_AFTER)
}

/// Checks every minute whether a backup is due.
pub async fn keep_backing_up(app: App) {
    loop {
        let app = app.clone();
        let _ = tokio::task::spawn_blocking(move || back_up_if_due(&app, Utc::now())).await;
        tokio::time::sleep(Duration::from_secs(60)).await;
    }
}

/// Returns whether it made a backup.
pub fn back_up_if_due(app: &AppState, now: DateTime<Utc>) -> bool {
    let due = settings(&app.read()).is_ok_and(|settings| is_due(&settings, now));
    due && back_up(app, now).is_ok()
}

/// Makes a backup, deletes the oldest ones, and notes how it went for the Admin page.
pub fn back_up(app: &AppState, now: DateTime<Utc>) -> Result<()> {
    let _only_one = match app.backing_up.try_lock() {
        Err(TryLockError::WouldBlock) => return Err(conflict("A backup is already being made.")),
        Err(TryLockError::Poisoned(poisoned)) => poisoned.into_inner(),
        Ok(guard) => guard,
    };
    let kept = settings(&app.read())?.kept;
    let result = write(&app.data_dir, now).and_then(|()| delete_oldest(&app.data_dir, kept));
    let problem = result.err().map(|problem| problem.to_string()).unwrap_or_default();
    {
        let db = app.db();
        set(&db, "backup_tried_at", &now.format("%Y-%m-%dT%H:%M:%SZ").to_string())?;
        set(&db, "backup_problem", &problem)?;
    }
    if problem.is_empty() {
        return Ok(());
    }
    internal(format!("could not make a backup: {problem}"));
    Err(conflict(format!("The backup couldn't be made: {problem}")))
}

type Problem = Box<dyn std::error::Error + Send + Sync>;

fn write(data_dir: &Path, now: DateTime<Utc>) -> std::result::Result<(), Problem> {
    let folder = data_dir.join(backup::KEPT_BACKUPS);
    std::fs::create_dir_all(&folder)?;
    clear_leftovers(data_dir);
    // A connection of its own lets people carry on working in the meantime.
    let db = Connection::open(data_dir.join(db::DATABASE_FILE))?;
    db.busy_timeout(Duration::from_secs(30))?;
    check_space(&db, data_dir, &folder)?;

    let unfinished = folder.join("unfinished.tmp");
    let written = File::create(&unfinished).map_err(Problem::from).and_then(|file| {
        backup::write(&db, data_dir, &file)?;
        file.sync_all()?;
        std::fs::rename(&unfinished, folder.join(now.format(NAME).to_string()))?;
        Ok(())
    });
    if written.is_err() {
        let _ = std::fs::remove_file(&unfinished);
    }
    written
}

/// Removes working files from backups that were cut short, such as by a power cut.
fn clear_leftovers(data_dir: &Path) {
    let is_old = |path: &Path| {
        let modified = path.metadata().and_then(|file| file.modified());
        modified.is_ok_and(|time| SystemTime::now().duration_since(time).is_ok_and(|age| age.as_secs() > 24 * 60 * 60))
    };
    for file in std::fs::read_dir(data_dir).into_iter().flatten().flatten() {
        let name = file.file_name().to_string_lossy().into_owned();
        let is_ours = (name.starts_with("backup-") || name.starts_with("download-")) && name.ends_with(".tmp");
        if is_ours && is_old(&file.path()) {
            let _ = std::fs::remove_file(file.path());
        }
    }
}

/// Refuses to start a backup that could fill the disk, because then nobody could save their work.
fn check_space(db: &Connection, data_dir: &Path, folder: &Path) -> std::result::Result<(), Problem> {
    let size = |sql: &str| db.query_row(sql, [], |row| row.get::<_, i64>(0)).map(|size| size as u64);
    let database = size("SELECT page_count * page_size FROM pragma_page_count, pragma_page_size")?;
    let files = size("SELECT coalesce(sum(size), 0) FROM attachments")?;
    // Copying and tidying the database needs room for two more of it beside the finished backup.
    for (place, needed) in [(data_dir, database * 2), (folder, database * 3 + files)] {
        if free_space(place).is_some_and(|free| free < needed) {
            let megabytes = needed.div_ceil(1024 * 1024);
            return Err(format!("there isn't enough disk space. It needs about {megabytes} MB free.").into());
        }
    }
    Ok(())
}

/// Nothing if the system can't say.
#[cfg(unix)]
fn free_space(folder: &Path) -> Option<u64> {
    let disk = rustix::fs::statvfs(folder).ok().filter(|disk| disk.f_blocks > 0)?;
    Some(disk.f_bavail * disk.f_frsize)
}

#[cfg(not(unix))]
fn free_space(_folder: &Path) -> Option<u64> {
    None
}

fn made_at(name: &str) -> Option<DateTime<Utc>> {
    NaiveDateTime::parse_from_str(name, NAME).ok().map(|time| time.and_utc())
}

/// The name and place of every backup in the folder, including those made before upgrades.
fn files(data_dir: &Path) -> Vec<(String, PathBuf)> {
    let folder = std::fs::read_dir(data_dir.join(backup::KEPT_BACKUPS));
    let files = folder.into_iter().flatten().flatten().map(|file| (file.file_name(), file.path()));
    files
        .filter_map(|(name, path)| Some((name.into_string().ok()?, path)))
        .filter(|(name, _)| made_at(name).is_some() || (name.starts_with("before-") && name.ends_with(".tar")))
        .collect()
}

fn delete_oldest(data_dir: &Path, kept: usize) -> std::result::Result<(), Problem> {
    let mut ours: Vec<_> =
        files(data_dir).into_iter().filter_map(|(name, path)| Some((made_at(&name)?, path))).collect();
    ours.sort();
    let extra = ours.len().saturating_sub(kept.max(1));
    for (_, path) in &ours[..extra] {
        std::fs::remove_file(path)?;
    }
    Ok(())
}

/// The backups on this server, newest first.
pub fn list(data_dir: &Path) -> Vec<Value> {
    let mut found: Vec<Value> = files(data_dir)
        .into_iter()
        .filter_map(|(name, path)| {
            let details = path.metadata().ok()?;
            let scheduled = made_at(&name);
            let time = scheduled.or_else(|| details.modified().ok().map(DateTime::from))?;
            Some(json!({
                "name": name,
                "size": details.len(),
                "created_at": time.format("%Y-%m-%dT%H:%M:%SZ").to_string(),
                "is_before_upgrade": scheduled.is_none(),
            }))
        })
        .collect();
    found.sort_by(|a, b| b["created_at"].as_str().cmp(&a["created_at"].as_str()));
    found
}

/// Where a backup is, if it is one of those listed.
pub fn find(data_dir: &Path, name: &str) -> Option<PathBuf> {
    files(data_dir).into_iter().find(|(found, _)| found == name).map(|(_, path)| path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_backup_is_due_once_a_night_and_catches_up() {
        let at = |text: &str| text.parse::<DateTime<Utc>>().unwrap();
        let due = |time: &str, tried: &str, problem: &str, now: &str| {
            let settings =
                Settings { time: parse_time(time), kept: 7, tried_at: tried.parse().ok(), problem: problem.into() };
            is_due(&settings, at(now))
        };
        let tried = "2027-01-05T02:00:30Z";
        assert!(!due("02:00", tried, "", "2027-01-06T01:59:00Z"));
        assert!(due("02:00", tried, "", "2027-01-06T02:00:00Z"));
        // Turned off overnight, and on again in the morning.
        assert!(due("02:00", tried, "", "2027-01-08T09:00:00Z"));
        assert!(!due("", tried, "", "2027-01-08T09:00:00Z"));
        // A failure is tried again after an hour.
        assert!(!due("02:00", tried, "disk full", "2027-01-05T02:30:00Z"));
        assert!(due("02:00", tried, "disk full", "2027-01-05T03:01:00Z"));
        // The clock was wrong before.
        assert!(due("02:00", "2031-01-01T00:00:00Z", "", "2027-01-05T03:00:00Z"));
    }
}
