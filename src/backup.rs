//! Saving everything to one file, and loading it on another server.
//!
//! A backup is a plain .tar file holding `data.db` and the `files` folder.

use std::fs::File;
use std::io::Write;
use std::path::{Component, Path};

use rusqlite::Connection;

use crate::db::{self, DATABASE_FILE, FILES_FOLDER};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

pub fn write(db: &Connection, data_dir: &Path, output: impl Write) -> Result<()> {
    let copy = data_dir.join(format!("backup-{}.tmp", crate::auth::random_token()));
    let result = write_with_copy(db, data_dir, &copy, output);
    let _ = std::fs::remove_file(&copy);
    result
}

fn write_with_copy(db: &Connection, data_dir: &Path, copy: &Path, output: impl Write) -> Result<()> {
    // VACUUM INTO takes a consistent copy even while people are working.
    db.execute("VACUUM INTO ?", [copy.to_str().ok_or("the data folder name is not valid text")?])?;
    // Leave sessions out, so a backup can't be used to act as someone.
    let cleaned = Connection::open(copy)?;
    cleaned.execute_batch("DELETE FROM sessions; VACUUM;")?;

    let mut archive = tar::Builder::new(output);
    archive.append_path_with_name(copy, DATABASE_FILE)?;
    let mut names = cleaned.prepare("SELECT stored_name FROM attachments")?;
    for name in names.query_map([], |row| row.get::<_, String>(0))? {
        let path = Path::new(FILES_FOLDER).join(name?);
        archive.append_path_with_name(data_dir.join(&path), &path)?;
    }
    archive.into_inner()?.flush()?;
    Ok(())
}

pub fn restore(file: &Path, data_dir: &Path) -> Result<()> {
    if data_dir.join(DATABASE_FILE).exists() {
        return Err(format!(
            "{} already holds data. Move it away first, or choose another folder with --data",
            data_dir.display()
        )
        .into());
    }
    std::fs::create_dir_all(data_dir.join(FILES_FOLDER))?;
    let temporary = data_dir.join("restore.tmp");
    let mut found_database = false;

    for entry in tar::Archive::new(File::open(file)?).entries()? {
        let mut entry = entry?;
        let path = entry.path()?.into_owned();
        // Accept only the two shapes we write, so a crafted file can't
        // place anything outside the data folder.
        let parts: Vec<Component> = path.components().collect();
        let destination = match parts.as_slice() {
            [Component::Normal(name)] if *name == DATABASE_FILE => {
                found_database = true;
                temporary.clone()
            }
            [Component::Normal(folder), Component::Normal(name)] if *folder == FILES_FOLDER => {
                data_dir.join(FILES_FOLDER).join(name)
            }
            _ => return Err(format!("this is not a Project Hub backup: unexpected {}", path.display()).into()),
        };
        std::io::copy(&mut entry, &mut File::create(destination)?)?;
    }
    if !found_database {
        return Err("this is not a Project Hub backup: it has no database".into());
    }

    let check = Connection::open(&temporary)?;
    let health: String = check.query_row("PRAGMA integrity_check", [], |row| row.get(0))?;
    if health != "ok" {
        return Err(format!("the backup is damaged: {health}").into());
    }
    drop(check);
    // Move the database into place last, so a failed restore never looks finished.
    std::fs::rename(&temporary, data_dir.join(DATABASE_FILE))?;
    db::open(data_dir)?;
    Ok(())
}
