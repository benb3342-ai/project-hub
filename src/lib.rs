//! Project Hub: project planning for small teams, in one program.
//!
//! - `api` holds the request handlers, one file per subject.
//! - `auth` covers passwords, sessions and permissions.
//! - `audit` keeps a log of who signed in, and who changed what people can do.
//! - `calendar` works out dates around weekends and working hours, and days that repeat.
//! - `db` opens and upgrades the SQLite database.
//! - `directory` signs people in with a company account, and `mail` sends the inbox by email.
//! - `git` reads news from GitHub and Forgejo, and `mentions` spots work item keys and people's names in text.
//! - `notifications` decides who hears about what.
//! - `rates` knows what each skill costs on any day.
//! - `spreadsheet` reads and writes CSV files.
//! - `backup` saves and restores everything as a single file, and `nightly` does so every night.
//! - `two_step` checks codes from a phone app, for people who sign in with more than a password.
//! - `web` serves the web interface, which is built into the program.

pub mod api;
pub mod audit;
pub mod auth;
pub mod backup;
pub mod calendar;
pub mod db;
pub mod directory;
pub mod error;
pub mod git;
pub mod mail;
pub mod mentions;
pub mod nightly;
pub mod notifications;
pub mod rates;
pub mod spreadsheet;
pub mod two_step;
pub mod web;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Instant;

use rusqlite::Connection;

pub type App = Arc<AppState>;

pub struct AppState {
    /// The connection that makes changes. Queries take well under a millisecond,
    /// so taking turns is simple and fast enough for the teams we aim at.
    db: Mutex<Connection>,
    /// A second one that can only read. A save waits for the disk to confirm it,
    /// and this lets everyone else keep loading pages in the meantime.
    reader: Mutex<Connection>,
    pub data_dir: PathBuf,
    /// Where backups are kept.
    pub backups: PathBuf,
    /// Set when the tool is served over HTTPS.
    pub secure_cookies: bool,
    /// Recent failed sign-ins for each email address.
    pub failed_logins: Mutex<HashMap<String, Vec<Instant>>>,
    /// Held while a backup is made, so there is only ever one at a time.
    pub backing_up: Mutex<()>,
}

impl AppState {
    pub fn new(
        data_dir: PathBuf,
        backups: PathBuf,
        secure_cookies: bool,
    ) -> Result<App, Box<dyn std::error::Error + Send + Sync>> {
        let db = db::open(&data_dir, &backups)?;
        let reader = db::open_reader(&data_dir)?;
        Ok(Arc::new(AppState {
            db: Mutex::new(db),
            reader: Mutex::new(reader),
            data_dir,
            backups,
            secure_cookies,
            failed_logins: Mutex::default(),
            backing_up: Mutex::default(),
        }))
    }

    /// Private work is left out unless it's for someone who can see it.
    pub fn db(&self) -> MutexGuard<'_, Connection> {
        // A panic elsewhere rolls its transaction back, so the connection stays usable.
        for_viewer(self.db.lock().unwrap_or_else(|poisoned| poisoned.into_inner()))
    }

    /// For requests that change nothing. It sees every change that has been saved.
    pub fn read(&self) -> MutexGuard<'_, Connection> {
        for_viewer(self.reader.lock().unwrap_or_else(|poisoned| poisoned.into_inner()))
    }
}

/// Tells the connection who is asking.
fn for_viewer(db: MutexGuard<'_, Connection>) -> MutexGuard<'_, Connection> {
    // Not knowing would show one person what only another may see, so stop instead.
    db::view_as(&db, auth::viewer()).expect("the database must know who is asking");
    db
}
