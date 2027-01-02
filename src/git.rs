//! Reading commits, branches, pull requests and build results from GitHub or Forgejo, and creating branches there.
//!
//! Project Hub asks the Git server for news; the server never has to reach
//! Project Hub. Forgejo's API grew out of GitHub's, so one reader suits both.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use chrono::{DateTime, Utc};
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Value, json};
use ureq::tls::{PemItem, RootCerts, TlsConfig, parse_pem};

use crate::api::move_by_itself;
use crate::auth::User;
use crate::mentions::{mentioned_in_branch, mentioned_numbers};
use crate::{App, db};

/// How often the server looks for news from each repository.
const MINUTES_BETWEEN_CHECKS: i64 = 5;
/// Limits on one check, so a huge repository can't use up the Git server's allowance.
/// Whatever is left over is picked up by the next check.
const MAX_BRANCHES_PER_CHECK: usize = 30;
const MAX_LIST_PAGES: usize = 10;
const MAX_BUILDS_PER_CHECK: i64 = 30;
/// Without a token GitHub answers only 60 questions an hour, so ask about fewer builds.
const MAX_BUILDS_WITHOUT_TOKEN: i64 = 1;
const MAX_RESPONSE: u64 = 50 * 1024 * 1024;

/// Reasons are written for the person who set up the link.
type Result<T> = std::result::Result<T, String>;

/// Only one check runs at a time.
static CHECKING: Mutex<()> = Mutex::new(());

pub struct Repository {
    /// "github" or "forgejo".
    pub kind: String,
    pub address: String,
    pub certificate: String,
    /// Such as `our-team/website`.
    pub name: String,
    pub token: String,
}

/// What people see when a token may not read something.
const NOT_ALLOWED: &str = "The Git server refused access. Check what the access token is allowed to read.";

struct Commit {
    sha: String,
    message: String,
    author: String,
    date: Option<String>,
}

struct Branch {
    name: String,
    head: String,
}

struct Pull {
    number: i64,
    title: String,
    body: String,
    branch: String,
    /// Its newest commit.
    head: String,
    author: String,
    status: &'static str,
    merged_at: Option<String>,
    updated_at: Option<String>,
}

/// Everything one check found, ready to be saved in one go.
struct News {
    branches: Vec<Branch>,
    /// Branches whose commits we read, and the commit each had reached.
    read: Vec<Branch>,
    commits: Vec<Commit>,
    pulls: Vec<Pull>,
}

// Talking to the Git server

/// Checks that a certificate can be read.
pub fn certificates(pem: &str) -> Result<Vec<ureq::tls::Certificate<'static>>> {
    let unreadable = "That certificate can't be read. It should start with -----BEGIN CERTIFICATE-----.";
    let mut found = Vec::new();
    for item in parse_pem(pem.as_bytes()) {
        if let PemItem::Certificate(certificate) = item.map_err(|_| unreadable)? {
            found.push(certificate);
        }
    }
    if found.is_empty() { Err(unreadable.into()) } else { Ok(found) }
}

struct Client<'a> {
    agent: ureq::Agent,
    repository: &'a Repository,
}

impl Client<'_> {
    fn new(repository: &Repository) -> Result<Client<'_>> {
        let trusted = match repository.certificate.as_str() {
            "" => RootCerts::WebPki,
            pem => RootCerts::Specific(Arc::new(certificates(pem)?)),
        };
        let agent = ureq::Agent::config_builder()
            .tls_config(TlsConfig::builder().root_certs(trusted).build())
            .timeout_global(Some(Duration::from_secs(20)))
            .http_status_as_error(false)
            // Following a redirect could hand the token to another server.
            .max_redirects(0)
            .max_redirects_will_error(false)
            .user_agent("project-hub")
            .build()
            .new_agent();
        Ok(Client { agent, repository })
    }

    /// The full address of something in the repository.
    fn api(&self, path: &str) -> String {
        let Repository { kind, address, name, .. } = self.repository;
        let api = match (kind.as_str(), address.as_str()) {
            ("github", "https://github.com") => "https://api.github.com".to_owned(),
            ("github", _) => format!("{address}/api/v3"),
            _ => format!("{address}/api/v1"),
        };
        format!("{api}/repos/{name}{path}")
    }

    fn authorization(&self) -> String {
        let word = if self.repository.kind == "github" { "Bearer" } else { "token" };
        format!("{word} {}", self.repository.token)
    }

    /// Reads one address below the repository's own. Also says whether there are more pages.
    fn get(&self, path: &str, query: &[(&str, &str)]) -> Result<(Value, bool)> {
        let Repository { address, name, token, .. } = self.repository;
        let mut request =
            self.agent.get(self.api(path)).query_pairs(query.iter().copied()).header("Accept", "application/json");
        if !token.is_empty() {
            request = request.header("Authorization", self.authorization());
        }
        let mut response = request.call().map_err(|cause| explain(address, &cause))?;
        let header =
            |name: &str| response.headers().get(name).and_then(|value| value.to_str().ok()).unwrap_or_default();
        match response.status().as_u16() {
            200 => {}
            401 => return Err("The Git server didn't accept the access token.".into()),
            403 | 429 if header("x-ratelimit-remaining") == "0" => {
                return Err("The Git server's hourly limit was reached. An access token raises it.".into());
            }
            403 => return Err(NOT_ALLOWED.into()),
            404 => {
                return Err(format!(
                    "{name} wasn't found. If it is private, it needs an access token that can read it."
                ));
            }
            300..=399 => return Err(format!("{name} has moved. Link it again with its new name or address.")),
            status => return Err(format!("The Git server answered with error {status}.")),
        }
        let more = header("link").contains("rel=\"next\"");
        let text = response.body_mut().with_config().limit(MAX_RESPONSE).read_to_string();
        let text = text.map_err(|cause| explain(address, &cause))?;
        let body = serde_json::from_str(&text).map_err(|_| format!("{address} didn't answer like a Git server."))?;
        Ok((body, more))
    }

    /// Adds something to the repository. `taken` is the answer when it can't be added as it is.
    fn post(&self, path: &str, body: &Value, taken: &str) -> Result<()> {
        let request = self.agent.post(self.api(path)).header("Accept", "application/json");
        let request = request.header("Authorization", self.authorization()).header("Content-Type", "application/json");
        let address = &self.repository.address;
        let response = request.send(body.to_string()).map_err(|cause| explain(address, &cause))?;
        match response.status().as_u16() {
            200 | 201 => Ok(()),
            // GitHub also answers 404 to hide what a token can't change.
            401 | 403 | 404 => Err(format!(
                "The access token for {} can't create branches. A project admin can give it one that can, in Settings.",
                self.repository.name
            )),
            409 | 422 => Err(taken.into()),
            status => Err(format!("The Git server answered with error {status}.")),
        }
    }

    /// Reads a list page by page until `enough` says to stop.
    fn list<T>(
        &self,
        path: &str,
        query: &[(&str, &str)],
        max_pages: usize,
        read: impl Fn(&Value) -> Option<T>,
        enough: impl Fn(&T) -> bool,
    ) -> Result<Vec<T>> {
        // Each server ignores the other's name for the page size.
        let query = [query, &[("per_page", "100"), ("limit", "50")]].concat();
        let mut found = Vec::new();
        for page in 1..=max_pages {
            let page = page.to_string();
            let (body, more) = self.get(path, &[query.as_slice(), &[("page", &page)]].concat())?;
            let entries = body.as_array().ok_or("The Git server's answer wasn't a list.")?;
            for entry in entries.iter().filter_map(&read) {
                if enough(&entry) {
                    return Ok(found);
                }
                found.push(entry);
            }
            if !more {
                break;
            }
        }
        Ok(found)
    }
}

fn explain(address: &str, cause: &ureq::Error) -> String {
    match cause {
        ureq::Error::Timeout(_) => format!("{address} took too long to answer."),
        ureq::Error::Rustls(_) | ureq::Error::Tls(_) => {
            format!("The certificate at {address} isn't trusted. An administrator can add its certificate authority.")
        }
        // A certificate problem can also arrive wrapped up as a connection problem.
        ureq::Error::Io(problem) if problem.to_string().contains("certificate") => {
            format!("The certificate at {address} isn't trusted. An administrator can add its certificate authority.")
        }
        _ if address.contains("//localhost") || address.contains("//127.") => format!(
            "Project Hub couldn't reach {address}. Inside Docker, that address means the container itself, so use the computer's name or network address instead."
        ),
        _ => format!("Project Hub couldn't reach {address}."),
    }
}

const TIME: &str = "%Y-%m-%dT%H:%M:%SZ";

fn now() -> String {
    Utc::now().format(TIME).to_string()
}

/// Git servers may use any time zone. We store UTC, like every other time.
fn time(value: &Value) -> Option<String> {
    let time = DateTime::parse_from_rfc3339(value.as_str()?).ok()?;
    Some(time.with_timezone(&Utc).format(TIME).to_string())
}

fn text(value: &Value) -> String {
    value.as_str().unwrap_or_default().to_owned()
}

fn read_commit(value: &Value) -> Option<Commit> {
    let details = &value["commit"];
    Some(Commit {
        sha: value["sha"].as_str()?.to_owned(),
        message: text(&details["message"]),
        author: text(&details["author"]["name"]),
        date: time(&details["committer"]["date"]),
    })
}

fn read_branch(value: &Value) -> Option<Branch> {
    // GitHub calls the commit's hash `sha`, and Forgejo calls it `id`.
    let head = value["commit"]["sha"].as_str().or(value["commit"]["id"].as_str())?;
    Some(Branch { name: value["name"].as_str()?.to_owned(), head: head.to_owned() })
}

fn read_pull(value: &Value) -> Option<Pull> {
    let merged_at = time(&value["merged_at"]);
    // Forgejo changes `ref` once the branch is deleted, but `label` keeps its name.
    // GitHub puts the owner in front, as in ada:web-12-fix.
    let label = text(&value["head"]["label"]);
    Some(Pull {
        number: value["number"].as_i64()?,
        title: text(&value["title"]),
        body: text(&value["body"]),
        branch: label.rsplit(':').next().unwrap_or_default().to_owned(),
        head: text(&value["head"]["sha"]),
        author: text(&value["user"]["login"]),
        status: match (value["state"].as_str(), value["draft"].as_bool()) {
            _ if merged_at.is_some() => "merged",
            (Some("open"), Some(true)) => "draft",
            (Some("open"), _) => "open",
            _ => "closed",
        },
        merged_at,
        updated_at: time(&value["updated_at"]),
    })
}

/// Checks that a repository can be read, and returns its name as the server writes it.
pub fn look_up(repository: &Repository) -> Result<String> {
    let (found, _) = Client::new(repository)?.get("", &[])?;
    found["full_name"].as_str().map(str::to_owned).ok_or_else(|| "That address isn't a Git server we know.".into())
}

/// Creates a branch from the newest commit on the repository's main branch.
pub fn create_branch(repository: &Repository, name: &str) -> Result<()> {
    let client = Client::new(repository)?;
    let (details, _) = client.get("", &[])?;
    let main_branch = text(&details["default_branch"]);
    let taken = format!("The Git server didn't accept {name}. There may already be a branch with that name.");
    if repository.kind == "github" {
        let (found, _) = client.get(&format!("/git/ref/heads/{main_branch}"), &[])?;
        let new = json!({ "ref": format!("refs/heads/{name}"), "sha": found["object"]["sha"] });
        client.post("/git/refs", &new, &taken)
    } else {
        client.post("/branches", &json!({ "new_branch_name": name, "old_branch_name": main_branch }), &taken)
    }
}

/// One thing that was built or tested, such as "test".
struct Job {
    name: String,
    result: &'static str,
}

/// Reads GitHub's checks or action runs, which both say how far along they are and how they ended.
fn read_jobs(list: &Value) -> Vec<Job> {
    let read = |job: &Value| Job {
        name: text(&job["name"]),
        result: match (job["status"].as_str(), job["conclusion"].as_str()) {
            (Some("completed"), Some("success" | "neutral" | "skipped")) => "passed",
            (Some("completed"), _) => "failed",
            _ => "running",
        },
    };
    list.as_array().into_iter().flatten().map(read).collect()
}

/// Reads the short notes that other programs leave on a commit. Forgejo uses these for its own actions too.
fn read_statuses(list: &Value) -> Vec<Job> {
    let read = |note: &Value| Job {
        name: text(&note["context"]),
        // GitHub says `state` and Forgejo says `status`.
        result: match note["state"].as_str().or(note["status"].as_str()) {
            Some("success" | "warning" | "skipped") => "passed",
            Some("pending") => "running",
            _ => "failed",
        },
    };
    list.as_array().into_iter().flatten().map(read).collect()
}

/// Everything that was built or tested for one commit.
fn jobs(client: &Client, head: &str) -> Result<Vec<Job>> {
    let every = [("per_page", "100"), ("limit", "50")];
    let statuses = || Ok(read_statuses(&client.get(&format!("/commits/{head}/status"), &every)?.0["statuses"]));
    if client.repository.kind != "github" {
        return statuses();
    }
    let mut jobs = match client.get(&format!("/commits/{head}/check-runs"), &every) {
        Ok((found, _)) => read_jobs(&found["check_runs"]),
        // GitHub's fine-grained tokens can't be allowed to read checks, but they can read its own actions.
        Err(problem) if problem == NOT_ALLOWED => {
            let query = [("head_sha", head), ("per_page", "100")];
            return Ok(read_jobs(&client.get("/actions/runs", &query)?.0["workflow_runs"]));
        }
        Err(problem) => return Err(problem),
    };
    jobs.extend(statuses()?);
    Ok(jobs)
}

/// Sums up what was tested, as one result and a few words about it.
fn sum_up(jobs: &[Job]) -> (Option<&'static str>, String) {
    let named = |result: &str| -> Vec<&str> {
        jobs.iter().filter(|job| job.result == result).map(|job| job.name.as_str()).collect()
    };
    let (failed, running) = (named("failed"), named("running"));
    if jobs.is_empty() {
        (None, String::new())
    } else if !failed.is_empty() {
        (Some("failed"), failed.join(", "))
    } else if !running.is_empty() {
        (Some("running"), format!("{} of {} finished", jobs.len() - running.len(), jobs.len()))
    } else {
        (Some("passed"), if jobs.len() == 1 { jobs[0].name.clone() } else { format!("all {}", jobs.len()) })
    }
}

/// Collects whatever is new. `known` holds the branches from last time, with the commit each was at.
fn collect(repository: &Repository, known: &[Branch], since: Option<&str>) -> Result<News> {
    let client = Client::new(repository)?;
    let (details, _) = client.get("", &[])?;
    let main_branch = text(&details["default_branch"]);

    let recent = [
        ("state", "all"),
        ("sort", if repository.kind == "github" { "updated" } else { "recentupdate" }),
        ("direction", "desc"),
    ];
    let pulls = client.list("/pulls", &recent, MAX_LIST_PAGES, read_pull, |pull| {
        // The list is newest first, so stop at the first one we have already seen.
        matches!((&pull.updated_at, since), (Some(updated), Some(since)) if updated.as_str() < since)
    })?;

    let branches = client.list("/branches", &[], MAX_LIST_PAGES, read_branch, |_| false)?;
    let mut changed: Vec<&Branch> =
        branches.iter().filter(|new| !known.iter().any(|old| old.name == new.name && old.head == new.head)).collect();
    changed.sort_by_key(|branch| branch.name != main_branch);

    let mut news = News { branches: Vec::new(), read: Vec::new(), commits: Vec::new(), pulls };
    for branch in changed.into_iter().take(MAX_BRANCHES_PER_CHECK) {
        let last_seen = known.iter().find(|old| old.name == branch.name);
        // Read further back on the main branch. Other branches mostly repeat what it holds.
        let max_pages = if branch.name == main_branch || last_seen.is_some() { MAX_LIST_PAGES } else { 1 };
        let query = [("sha", branch.head.as_str()), ("stat", "false"), ("verification", "false"), ("files", "false")];
        news.commits.extend(client.list("/commits", &query, max_pages, read_commit, |commit| {
            known.iter().any(|old| old.head == commit.sha)
        })?);
        news.read.push(Branch { name: branch.name.clone(), head: branch.head.clone() });
    }
    news.branches = branches;
    Ok(news)
}

// Saving what was found

/// Checks every linked repository that is due. Runs for as long as the server does.
pub async fn keep_checking(app: App) {
    let mut every_minute = tokio::time::interval(Duration::from_secs(60));
    loop {
        every_minute.tick().await;
        let app = app.clone();
        let _ = tokio::task::spawn_blocking(move || {
            for id in due(&app.db()).unwrap_or_default() {
                check(&app, id);
            }
        })
        .await;
    }
}

fn due(db: &Connection) -> rusqlite::Result<Vec<i64>> {
    // Allow half a minute, so a check that took a few seconds doesn't push the next one back.
    db.prepare(
        "SELECT id FROM repositories WHERE (checked_at IS NULL OR unixepoch('now') - unixepoch(checked_at) >= ?)
           AND project_id IN (SELECT id FROM projects WHERE archived_at IS NULL AND deleted_at IS NULL)",
    )?
    .query_map([MINUTES_BETWEEN_CHECKS * 60 - 30], |row| row.get(0))?
    .collect()
}

/// Looks for news from one repository, and notes any problem beside it for people to see.
pub fn check(app: &App, id: i64) {
    let _one_at_a_time = CHECKING.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let found = find(&app.db(), id);
    let (repository, known, since) = match found {
        Ok(Some(found)) => found,
        // It was unlinked in the meantime.
        Ok(None) => return,
        Err(cause) => return eprintln!("error: {cause}"),
    };
    // The database is free while we wait for the Git server.
    let started = now();
    let outcome = collect(&repository, &known, since.as_deref());

    let mut db = app.db();
    let problem = match outcome {
        Ok(news) => match save(&mut db, id, &news, &started) {
            Ok(()) => {
                drop(db);
                if let Err(cause) = check_builds(app, id, &repository) {
                    eprintln!("error: {cause}");
                }
                db = app.db();
                None
            }
            Err(cause) => {
                eprintln!("error: {}", cause.message);
                Some(cause.message)
            }
        },
        Err(problem) => Some(problem),
    };
    let saved = db.execute(
        "UPDATE repositories SET checked_at = ?1, problem = ?2,
                read_until = CASE WHEN ?2 IS NULL THEN ?3 ELSE read_until END WHERE id = ?4",
        params![now(), problem, started, id],
    );
    if let Err(cause) = saved {
        eprintln!("error: {cause}");
    }
}

/// Asks how the builds are going for each open pull request that is linked to work.
/// A problem here is noted beside the repository, and doesn't stop the rest of its news.
fn check_builds(app: &App, id: i64, repository: &Repository) -> rusqlite::Result<()> {
    let most = if repository.token.is_empty() { MAX_BUILDS_WITHOUT_TOKEN } else { MAX_BUILDS_PER_CHECK };
    // Those still waiting for a result come first. A finished one can change too, if someone runs it again.
    let builds: Vec<(String, String)> = app
        .db()
        .prepare(
            "SELECT pull, head FROM builds WHERE repository_id = ?
             ORDER BY coalesce(result, '') IN ('passed', 'failed'), CAST(pull AS INTEGER) DESC LIMIT ?",
        )?
        .query_map(params![id, most], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    let read = || -> Result<Vec<_>> {
        let client = Client::new(repository)?;
        builds.iter().map(|(pull, head)| Ok((pull, head, sum_up(&jobs(&client, head)?)))).collect()
    };
    let found = read();
    let db = app.db();
    for (pull, head, (result, detail)) in found.iter().flatten() {
        db.execute(
            "UPDATE builds SET result = ?, detail = ? WHERE repository_id = ? AND pull = ? AND head = ?",
            params![result, detail, id, pull, head],
        )?;
    }
    db.execute("UPDATE repositories SET build_problem = ? WHERE id = ?", params![found.err(), id])?;
    Ok(())
}

type Found = (Repository, Vec<Branch>, Option<String>);

fn find(db: &Connection, id: i64) -> rusqlite::Result<Option<Found>> {
    let found = db
        .query_row(
            // Go back a few minutes further, in case the two servers' clocks disagree.
            "SELECT kind, address, certificate, repositories.name, token,
                    strftime('%Y-%m-%dT%H:%M:%SZ', read_until, '-10 minutes')
             FROM repositories JOIN git_servers ON git_servers.id = server_id WHERE repositories.id = ?",
            [id],
            |row| {
                let repository = Repository {
                    kind: row.get(0)?,
                    address: row.get(1)?,
                    certificate: row.get(2)?,
                    name: row.get(3)?,
                    token: row.get(4)?,
                };
                Ok((repository, row.get(5)?))
            },
        )
        .optional()?;
    let Some((repository, since)) = found else { return Ok(None) };
    let known = db
        .prepare("SELECT name, head FROM branches WHERE repository_id = ?")?
        .query_map([id], |row| Ok(Branch { name: row.get(0)?, head: row.get(1)? }))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(Some((repository, known, since)))
}

/// One line of `git_links`, before we know which work items it belongs to.
struct Link<'a> {
    kind: &'a str,
    reference: &'a str,
    title: &'a str,
    author: &'a str,
    status: Option<&'a str>,
    date: Option<&'a str>,
}

/// Links the work items with these numbers, including any that have moved to another project. Numbers that don't exist are ignored.
fn link(
    db: &Connection,
    repository_id: i64,
    project_id: i64,
    numbers: impl IntoIterator<Item = i64>,
    link: &Link,
) -> rusqlite::Result<()> {
    let mut insert = db.prepare_cached(
        "INSERT INTO git_links (item_id, repository_id, kind, ref, title, author, status, happened_at)
         SELECT item_id, ?1, ?2, ?3, ?4, ?5, ?6, ?7 FROM every_number WHERE project_id = ?8 AND number = ?9
         ON CONFLICT DO NOTHING",
    )?;
    for number in numbers {
        let Link { kind, reference, title, author, status, date } = link;
        insert.execute(params![repository_id, kind, reference, title, author, status, date, project_id, number])?;
    }
    Ok(())
}

/// `started` is when we began to ask, so anything newer than that is left alone.
fn save(db: &mut Connection, id: i64, news: &News, started: &str) -> crate::error::Result<()> {
    let tx = db.transaction()?;
    db::view_as(&tx, db::ITSELF)?;
    let found = tx
        .query_row(
            "SELECT project_id, key, merged_state_id, repositories.created_by, repositories.created_at
             FROM repositories JOIN projects ON projects.id = project_id WHERE repositories.id = ?",
            [id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?)),
        )
        .optional()?;
    let Some((project_id, key, merged_state, linked_by, linked_at)) = found else { return Ok(()) };
    let (key, merged_state, linked_by, linked_at): (String, Option<i64>, i64, String) =
        (key, merged_state, linked_by, linked_at);

    for commit in &news.commits {
        let Commit { sha, message, author, date } = commit;
        let title = message.lines().next().unwrap_or_default();
        let details = Link { kind: "commit", reference: sha, title, author, status: None, date: date.as_deref() };
        link(&tx, id, project_id, mentioned_numbers(message, &key), &details)?;
    }

    // Branches come and go, so list them afresh. One that someone created while we were asking stays.
    tx.execute(
        "DELETE FROM git_links WHERE repository_id = ? AND kind = 'branch' AND coalesce(happened_at, '') < ?",
        params![id, started],
    )?;
    for Branch { name, .. } in &news.branches {
        let details = Link { kind: "branch", reference: name, title: name, author: "", status: None, date: None };
        link(&tx, id, project_id, mentioned_in_branch(name, &key), &details)?;
    }
    let names = json!(news.branches.iter().map(|branch| &branch.name).collect::<Vec<_>>()).to_string();
    tx.execute(
        "DELETE FROM branches WHERE repository_id = ? AND name NOT IN (SELECT value FROM json_each(?))",
        params![id, names],
    )?;
    for Branch { name, head } in &news.read {
        tx.execute(
            "INSERT OR REPLACE INTO branches (repository_id, name, head) VALUES (?, ?, ?)",
            params![id, name, head],
        )?;
    }

    for pull in &news.pulls {
        let number = pull.number.to_string();
        // A title or branch says what the work is for. A mention further down may be in passing.
        let mut main_items = mentioned_numbers(&pull.title, &key);
        main_items.extend(mentioned_in_branch(&pull.branch, &key));
        let already_merged: Vec<i64> = tx
            .prepare_cached("SELECT item_id FROM git_links WHERE repository_id = ? AND kind = 'pull' AND ref = ? AND status = 'merged'")?
            .query_map(params![id, number], |row| row.get(0))?
            .collect::<rusqlite::Result<_>>()?;

        tx.execute("DELETE FROM git_links WHERE repository_id = ? AND kind = 'pull' AND ref = ?", params![id, number])?;
        let details = Link {
            kind: "pull",
            reference: &number,
            title: &pull.title,
            author: &pull.author,
            status: Some(pull.status),
            date: pull.updated_at.as_deref(),
        };
        link(&tx, id, project_id, &main_items | &mentioned_numbers(&pull.body, &key), &details)?;

        // Only what is still open, and linked to work, needs its builds watched.
        if matches!(pull.status, "open" | "draft") && !pull.head.is_empty() {
            tx.execute(
                "INSERT INTO builds (repository_id, pull, head) SELECT ?1, ?2, ?3 WHERE EXISTS
                     (SELECT 1 FROM git_links WHERE repository_id = ?1 AND kind = 'pull' AND ref = ?2)
                 ON CONFLICT DO UPDATE SET head = excluded.head, result = NULL, detail = '' WHERE head <> excluded.head",
                params![id, number, pull.head],
            )?;
        } else {
            tx.execute("DELETE FROM builds WHERE repository_id = ? AND pull = ?", params![id, number])?;
        }

        // Leave work alone if the merge happened before the repository was linked.
        let is_new_merge = pull.merged_at.as_ref().is_some_and(|merged| *merged >= linked_at);
        if let Some(state) = merged_state.filter(|_| is_new_merge) {
            for item_number in main_items {
                // Work that has moved to another project stays where it is there.
                let item: Option<i64> = db::value(
                    &tx,
                    "SELECT items.id FROM live_items AS items JOIN states ON states.id = state_id
                     WHERE items.project_id = ? AND number = ? AND category NOT IN ('done', 'cancelled')",
                    [project_id, item_number],
                )?;
                if let Some(item) = item.filter(|item| !already_merged.contains(item)) {
                    let user = User::behind_the_scenes(linked_by);
                    move_by_itself(&tx, &user, item, state, &format!("Pull request #{number}"))?;
                }
            }
        }
    }
    tx.commit()?;
    Ok(())
}

/// Where people can see a commit, branch or pull request. Built here rather than
/// taken from the Git server's answer, so an answer can't slip in a harmful link.
pub fn page_address(kind: &str, server: &str, repository: &str, link: &str, reference: &str) -> String {
    let folder = match (link, kind) {
        ("commit", _) => "commit",
        ("branch", "github") => "tree",
        ("branch", _) => "src/branch",
        (_, "github") => "pull",
        _ => "pulls",
    };
    // Branch names can hold almost anything, so escape all but the plainest characters.
    let mut safe = String::new();
    for byte in reference.bytes() {
        match byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'/' => safe.push(byte as char),
            _ => safe.push_str(&format!("%{byte:02X}")),
        }
    }
    format!("{server}/{repository}/{folder}/{safe}")
}
