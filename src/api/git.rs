//! Git servers, and the repositories linked to each project.

use axum::Json;
use axum::extract::{Path, State};
use rusqlite::{Connection, OptionalExtension, params};
use serde::Deserialize;
use serde_json::{Value, json};

use super::{in_background, required_text};
use crate::audit::{self, Kind};
use crate::auth::{Role, User, require_role};
use crate::error::{Result, conflict, invalid, not_found};
use crate::git::{self, Repository};
use crate::mentions::mentioned_in_branch;
use crate::{App, db};

fn done() -> Result<Json<Value>> {
    Ok(Json(json!({ "ok": true })))
}

// Servers, which administrators manage

#[derive(Deserialize)]
pub struct ServerFields {
    name: String,
    kind: String,
    address: String,
    #[serde(default)]
    certificate: String,
}

impl ServerFields {
    fn checked(self) -> Result<ServerFields> {
        let name = required_text(&self.name, "The name", 100)?;
        if !["github", "forgejo"].contains(&self.kind.as_str()) {
            return Err(invalid("Choose GitHub or Forgejo."));
        }
        let address = required_text(&self.address, "The address", 300)?.trim_end_matches('/').to_owned();
        let host = address.strip_prefix("https://").or(address.strip_prefix("http://")).unwrap_or_default();
        let is_plain = |c: char| c.is_ascii_alphanumeric() || "-._:/[]".contains(c);
        if host.is_empty() || host.starts_with('/') || !host.chars().all(is_plain) {
            return Err(invalid("The address must look like https://git.example.com."));
        }
        let certificate = self.certificate.trim().to_owned();
        if !certificate.is_empty() {
            git::certificates(&certificate).map_err(invalid)?;
        }
        Ok(ServerFields { name, address, certificate, kind: self.kind })
    }
}

pub async fn list_servers(State(app): State<App>, _user: User) -> Result<Json<Vec<Value>>> {
    let sql = "SELECT id, name, kind, address, certificate FROM git_servers ORDER BY name COLLATE NOCASE";
    Ok(Json(db::rows(&app.read(), sql, [])?))
}

pub async fn create_server(State(app): State<App>, user: User, Json(new): Json<ServerFields>) -> Result<Json<Value>> {
    user.require_admin()?;
    let new = new.checked()?;
    let db = app.db();
    db.execute(
        "INSERT INTO git_servers (name, kind, address, certificate) VALUES (?, ?, ?, ?)",
        params![new.name, new.kind, new.address, new.certificate],
    )?;
    let id = db.last_insert_rowid();
    audit::note(&db, user.id, Kind::Settings, format!("added the Git server {} ({})", new.name, new.address))?;
    Ok(Json(json!({ "id": id })))
}

pub async fn update_server(
    State(app): State<App>,
    user: User,
    Path(id): Path<i64>,
    Json(server): Json<ServerFields>,
) -> Result<Json<Value>> {
    user.require_admin()?;
    let server = server.checked()?;
    let db = app.db();
    let changed = db.execute(
        "UPDATE git_servers SET name = ?, kind = ?, address = ?, certificate = ? WHERE id = ?",
        params![server.name, server.kind, server.address, server.certificate, id],
    )?;
    if changed == 0 {
        return Err(not_found("That Git server"));
    }
    audit::note(&db, user.id, Kind::Settings, format!("changed the Git server {} ({})", server.name, server.address))?;
    done()
}

pub async fn delete_server(State(app): State<App>, user: User, Path(id): Path<i64>) -> Result<Json<Value>> {
    user.require_admin()?;
    let db = app.db();
    if db::exists(&db, "SELECT 1 FROM repositories WHERE server_id = ?", [id])? {
        return Err(conflict("Projects use this Git server. Unlink their repositories first."));
    }
    let name: Option<String> = db::value(&db, "DELETE FROM git_servers WHERE id = ? RETURNING name", [id])?;
    let name = name.ok_or_else(|| not_found("That Git server"))?;
    audit::note(&db, user.id, Kind::Settings, format!("deleted the Git server {name}"))?;
    done()
}

// Repositories, which project admins link

/// The access token is never sent back, only whether there is one.
pub async fn list(State(app): State<App>, user: User, Path(project_id): Path<i64>) -> Result<Json<Vec<Value>>> {
    let db = app.read();
    require_role(&db, &user, project_id, Role::Viewer)?;
    Ok(Json(db::rows(
        &db,
        "SELECT repositories.id, repositories.name, git_servers.name AS server_name,
                address || '/' || repositories.name AS address, token <> '' AS is_token_set,
                merged_state_id, checked_at, problem, build_problem
         FROM repositories JOIN git_servers ON git_servers.id = server_id
         WHERE project_id = ? ORDER BY repositories.name",
        [project_id],
    )?))
}

#[derive(Deserialize)]
pub struct NewRepository {
    server_id: i64,
    /// Such as `our-team/website`, or its full web address.
    name: String,
    #[serde(default)]
    token: String,
    merged_state_id: Option<i64>,
}

/// Accepts what people are likely to paste, and returns `owner/name`.
fn repository_name(given: &str, server: &str) -> Result<String> {
    let name = given.trim().trim_start_matches(server).trim_matches('/').trim_end_matches(".git");
    let is_good = |part: &str| {
        !part.is_empty()
            && !part.chars().all(|c| c == '.')
            && part.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))
    };
    match name.split_once('/') {
        Some((owner, repository)) if is_good(owner) && is_good(repository) => Ok(name.to_owned()),
        _ => Err(invalid(format!("The repository must look like owner/name, or be an address on {server}."))),
    }
}

fn checked_token(given: &str) -> Result<String> {
    let token = given.trim();
    if token.len() <= 1000 && token.bytes().all(|b| b.is_ascii_graphic()) {
        Ok(token.to_owned())
    } else {
        Err(invalid("That doesn't look like an access token."))
    }
}

fn check_state(db: &Connection, project_id: i64, state_id: Option<i64>) -> Result<()> {
    match state_id {
        Some(id) if !db::exists(db, "SELECT 1 FROM states WHERE id = ? AND project_id = ?", [id, project_id])? => {
            Err(invalid("That column isn't available in this project."))
        }
        _ => Ok(()),
    }
}

/// Links a repository, once the Git server has shown that we can read it.
pub async fn create(
    State(app): State<App>,
    user: User,
    Path(project_id): Path<i64>,
    Json(new): Json<NewRepository>,
) -> Result<Json<Value>> {
    let token = checked_token(&new.token)?;
    let mut repository = {
        let db = app.db();
        require_role(&db, &user, project_id, Role::Admin)?;
        check_state(&db, project_id, new.merged_state_id)?;
        let (kind, address, certificate): (String, String, String) = db
            .query_row("SELECT kind, address, certificate FROM git_servers WHERE id = ?", [new.server_id], |row| {
                Ok((row.get(0)?, row.get(1)?, row.get(2)?))
            })
            .optional()?
            .ok_or_else(|| not_found("That Git server"))?;
        let name = repository_name(&new.name, &address)?;
        Repository { kind, address, certificate, name, token }
    };
    repository = in_background(move || {
        repository.name = git::look_up(&repository)?;
        Ok(repository)
    })
    .await?
    .map_err(|problem: String| invalid(problem))?;
    let name = repository_name(&repository.name, &repository.address)?;

    let id = {
        let db = app.db();
        let already = "SELECT 1 FROM repositories WHERE project_id = ? AND server_id = ? AND name = ?";
        if db::exists(&db, already, params![project_id, new.server_id, name])? {
            return Err(conflict("That repository is already linked."));
        }
        db.execute(
            &format!(
                "INSERT INTO repositories (project_id, server_id, name, token, merged_state_id, created_by, created_at)
                 VALUES (?, ?, ?, ?, ?, ?, {})",
                db::NOW
            ),
            params![project_id, new.server_id, name, repository.token, new.merged_state_id, user.id],
        )?;
        let id = db.last_insert_rowid();
        let project = audit::project_name(&db, project_id)?;
        audit::note(&db, user.id, Kind::Settings, format!("linked the repository {name} to {project}"))?;
        id
    };
    // The first look can take a while, so don't make anyone wait for it.
    tokio::task::spawn_blocking(move || git::check(&app, id));
    Ok(Json(json!({ "id": id })))
}

#[derive(Deserialize)]
pub struct RepositoryChanges {
    /// Leave out to keep the present token. Empty removes it.
    token: Option<String>,
    merged_state_id: Option<i64>,
}

fn project_of(db: &Connection, id: i64) -> Result<i64> {
    let project = db::value(db, "SELECT project_id FROM repositories WHERE id = ?", [id])?;
    project.ok_or_else(|| not_found("That repository"))
}

pub async fn update(
    State(app): State<App>,
    user: User,
    Path(id): Path<i64>,
    Json(changes): Json<RepositoryChanges>,
) -> Result<Json<Value>> {
    let token = changes.token.map(|token| checked_token(&token)).transpose()?;
    let db = app.db();
    let project_id = project_of(&db, id)?;
    require_role(&db, &user, project_id, Role::Admin)?;
    check_state(&db, project_id, changes.merged_state_id)?;
    db.execute(
        "UPDATE repositories SET token = coalesce(?, token), merged_state_id = ? WHERE id = ?",
        params![token, changes.merged_state_id, id],
    )?;
    if token.is_some() {
        let name: Option<String> = db::value(&db, "SELECT name FROM repositories WHERE id = ?", [id])?;
        let name = name.unwrap_or_default();
        audit::note(&db, user.id, Kind::Settings, format!("changed the access token for the repository {name}"))?;
    }
    done()
}

/// Unlinks a repository. Nothing on the Git server changes.
pub async fn delete(State(app): State<App>, user: User, Path(id): Path<i64>) -> Result<Json<Value>> {
    let db = app.db();
    let project_id = project_of(&db, id)?;
    require_role(&db, &user, project_id, Role::Admin)?;
    let name: Option<String> = db::value(&db, "DELETE FROM repositories WHERE id = ? RETURNING name", [id])?;
    let (name, project) = (name.unwrap_or_default(), audit::project_name(&db, project_id)?);
    audit::note(&db, user.id, Kind::Settings, format!("unlinked the repository {name} from {project}"))?;
    done()
}

/// Looks for news straight away, rather than waiting for the next regular check.
pub async fn check(State(app): State<App>, user: User, Path(id): Path<i64>) -> Result<Json<Value>> {
    {
        let db = app.db();
        require_role(&db, &user, project_of(&db, id)?, Role::Member)?;
    }
    in_background(move || git::check(&app, id)).await?;
    done()
}

#[derive(Deserialize)]
pub struct NewBranch {
    repository_id: i64,
    name: String,
}

/// Git's own rules for names, and a little stricter, so that a name works everywhere.
fn checked_branch(name: &str) -> Result<&str> {
    let name = name.trim();
    let is_good = |part: &str| !part.is_empty() && !part.starts_with(['.', '-']) && !part.ends_with(".lock");
    let is_plain = name.chars().all(|c| c.is_ascii_alphanumeric() || "-_./".contains(c));
    if name.len() <= 200 && is_plain && name.split('/').all(is_good) && !name.contains("..") && !name.ends_with('.') {
        Ok(name)
    } else {
        Err(invalid("A branch name can have letters, numbers, dashes, dots and slashes, but no spaces."))
    }
}

/// Creates a branch for a work item on the Git server.
pub async fn create_branch(
    State(app): State<App>,
    user: User,
    Path(item_id): Path<i64>,
    Json(new): Json<NewBranch>,
) -> Result<Json<Value>> {
    let name = checked_branch(&new.name)?.to_owned();
    let repository = {
        let db = app.db();
        let item = "SELECT project_id, key, number FROM live_items AS items JOIN projects ON projects.id = project_id
                    WHERE items.id = ?";
        let (project_id, key, number): (i64, String, i64) = db
            .query_row(item, [item_id], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
            .optional()?
            .ok_or_else(|| not_found("That work item"))?;
        require_role(&db, &user, project_id, Role::Member)?;
        if !mentioned_in_branch(&name, &key).contains(&number) {
            return Err(invalid(format!(
                "Keep {key}-{number} in the name, so that the branch shows on this work item."
            )));
        }
        db.query_row(
            "SELECT kind, address, certificate, repositories.name, token
             FROM repositories JOIN git_servers ON git_servers.id = server_id WHERE repositories.id = ? AND project_id = ?",
            [new.repository_id, project_id],
            |row| {
                Ok(Repository {
                    kind: row.get(0)?,
                    address: row.get(1)?,
                    certificate: row.get(2)?,
                    name: row.get(3)?,
                    token: row.get(4)?,
                })
            },
        )
        .optional()?
        .ok_or_else(|| not_found("That repository"))?
    };
    if repository.token.is_empty() {
        return Err(invalid(format!("{} needs an access token that can create branches.", repository.name)));
    }
    let branch = name.clone();
    in_background(move || git::create_branch(&repository, &branch)).await?.map_err(invalid)?;
    // Show it straight away. The next regular check finds it again.
    app.db().execute(
        &format!(
            "INSERT INTO git_links (item_id, repository_id, kind, ref, title, happened_at)
             VALUES (?1, ?2, 'branch', ?3, ?3, {}) ON CONFLICT DO NOTHING",
            db::NOW
        ),
        params![item_id, new.repository_id, name],
    )?;
    done()
}

/// The commits, branches and pull requests that mention a work item, newest first.
pub fn links_for(db: &Connection, item_id: i64) -> Result<Vec<Value>> {
    let mut links = db::rows(
        db,
        "SELECT git_links.kind, ref, title, author, status, happened_at, repositories.name AS repository,
                git_servers.kind AS server_kind, address, builds.result AS build, builds.detail AS build_detail
         FROM git_links JOIN repositories ON repositories.id = git_links.repository_id
         JOIN git_servers ON git_servers.id = server_id
         LEFT JOIN builds ON builds.repository_id = repositories.id AND git_links.kind = 'pull' AND pull = ref
         WHERE item_id = ? ORDER BY happened_at DESC, ref",
        [item_id],
    )?;
    for link in &mut links {
        let part = |name: &str| link[name].as_str().unwrap_or_default();
        let url =
            git::page_address(part("server_kind"), part("address"), part("repository"), part("kind"), part("ref"));
        link["url"] = json!(url);
    }
    Ok(links)
}

#[cfg(test)]
mod tests {
    use super::{checked_branch, repository_name};

    #[test]
    fn branch_names_follow_gits_rules() {
        for good in ["WEB-12-fit-the-rack", "feature/web-12", "a.b_c"] {
            assert!(checked_branch(good).is_ok(), "{good}");
        }
        for bad in ["", "web 12", "-x", "a//b", "/a", "a/", "a..b", "a.lock", "a/.b", "a.", "a~1", "a?b"] {
            assert!(checked_branch(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn repository_names_can_be_pasted_addresses() {
        let server = "https://github.com";
        for given in ["ada/rack", " https://github.com/ada/rack.git ", "https://github.com/ada/rack/"] {
            assert_eq!(repository_name(given, server).unwrap(), "ada/rack");
        }
        for given in ["rack", "../..", "ada/rack/issues", "https://elsewhere.com/ada/rack", "ada/ra?ck", ""] {
            assert!(repository_name(given, server).is_err(), "{given}");
        }
    }
}
