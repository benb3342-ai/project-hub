//! A test server, and people who use it the way the web interface does.
#![allow(dead_code)] // Each test file uses a different part of this.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use http_body_util::BodyExt;
use project_hub::{App, AppState, api};
use serde_json::{Value, json};
use tower::ServiceExt;

pub const PASSWORD: &str = "correct horse battery";

/// Takes a copy of today's database back to how version 16 kept it, for tests that upgrade older data.
/// Add to this whenever a new file in `src/schema` adds something.
pub const BACK_TO_16: &str = "
    DROP VIEW held_up;
    DROP VIEW live_items;
    CREATE VIEW live_items AS SELECT * FROM items WHERE deleted_at IS NULL;
    DROP TABLE risk_items;
    DROP TABLE risks;
    DROP TABLE initiative_epics;
    DROP TABLE initiatives;
    DROP TABLE goal_items;
    DROP TABLE goal_measures;
    DROP TABLE goals;
    DROP INDEX items_by_release;
    DROP INDEX items_by_module;
    ALTER TABLE items DROP COLUMN release_id;
    ALTER TABLE items DROP COLUMN module_id;
    DROP TABLE releases;
    DROP TABLE modules;
    DROP TABLE timers;
    DROP TABLE sent_weeks;
    ALTER TABLE users DROP COLUMN approver_id;
    DROP INDEX time_entries_by_person;
    ALTER TABLE time_entries DROP COLUMN is_overtime;
    ALTER TABLE estimate_lines DROP COLUMN is_overtime;
    ALTER TABLE estimates DROP COLUMN rates_on;
    DROP TABLE skill_rates;
    ALTER TABLE skills ADD COLUMN hourly_rate INTEGER;
    ALTER TABLE skills ADD COLUMN day_rate INTEGER;
    DROP TABLE what_if_dates;
    DROP TABLE what_if_plans;
    ALTER TABLE dependencies DROP COLUMN kind;
    ALTER TABLE dependencies DROP COLUMN gap;
    DROP TABLE poker_cards;
    DROP TABLE poker_rounds;
    DROP TABLE sprint_routines;
    DROP TABLE votes;
    DROP TABLE item_readers;
    ALTER TABLE items DROP COLUMN is_private;
    DROP TABLE item_helpers;
    DROP TABLE reactions;
    DROP VIEW live_comments;
    DROP INDEX comments_by_parent;
    ALTER TABLE comments DROP COLUMN parent_id;
    CREATE VIEW live_comments AS SELECT * FROM comments WHERE deleted_at IS NULL;
    DROP INDEX users_by_directory;
    ALTER TABLE users DROP COLUMN directory_id;
    ALTER TABLE users DROP COLUMN is_gone;
    ALTER TABLE users DROP COLUMN email_news;
    DROP INDEX notifications_to_email;
    ALTER TABLE notifications DROP COLUMN is_emailed;
    DROP TABLE audit;
    DROP TABLE access_tokens;
    ALTER TABLE sessions DROP COLUMN started_at;
    ALTER TABLE sessions DROP COLUMN used_at;
    ALTER TABLE sessions DROP COLUMN device;
    DROP TABLE builds;
    ALTER TABLE repositories DROP COLUMN build_problem;
    DROP TABLE project_links;
    DROP VIEW live_items;
    CREATE VIEW live_items AS SELECT * FROM items WHERE deleted_at IS NULL;
    DROP VIEW live_pages;
    CREATE VIEW live_pages AS SELECT * FROM pages WHERE deleted_at IS NULL;
    ALTER TABLE projects DROP COLUMN archived_at;
    ALTER TABLE projects DROP COLUMN deleted_at;
    ALTER TABLE projects DROP COLUMN deleted_by;
    DROP TABLE request_forms;
    DROP TABLE requests;
    DROP TABLE project_templates;
    DROP TABLE rules;
    ALTER TABLE states DROP COLUMN comes_from;
    ALTER TABLE states DROP COLUMN movers;
    ALTER TABLE states DROP COLUMN needs;
    DROP TABLE page_drafts;
    DROP TABLE two_step;
    DROP TABLE recovery_codes;
    DROP INDEX notifications_by_page_comment;
    ALTER TABLE notifications DROP COLUMN page_comment_id;
    DROP VIEW live_page_comments;
    DROP TABLE page_comments;
    DROP TABLE page_templates;
    ALTER TABLE pages DROP COLUMN position;
    DROP TABLE estimate_versions;
    DROP TABLE spending;
    DROP INDEX estimates_by_epic;
    ALTER TABLE estimates DROP COLUMN epic_id;
    ALTER TABLE estimate_lines DROP COLUMN hours_expected;
    DROP TABLE holidays;
    DROP TABLE baseline_items;
    DROP TABLE baseline_milestones;
    DROP TABLE baselines;
    DROP TABLE status_reports;
    DROP INDEX items_by_milestone;
    ALTER TABLE items DROP COLUMN milestone_id;
    DROP TABLE estimate_costs;
    ALTER TABLE estimates DROP COLUMN contingency;
    ALTER TABLE estimates DROP COLUMN margin;
    ALTER TABLE estimate_lines DROP COLUMN best_hours;
    ALTER TABLE estimate_lines DROP COLUMN worst_hours;
    ALTER TABLE library_tasks DROP COLUMN best_hours;
    ALTER TABLE library_tasks DROP COLUMN worst_hours;";

/// A data folder that is removed when the test ends.
pub struct Folder(pub PathBuf);

impl Folder {
    pub fn new() -> Folder {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let name = format!("project-hub-test-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed));
        Folder(std::env::temp_dir().join(name))
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub struct Server {
    pub folder: Folder,
    pub app: App,
    router: Router,
}

/// One person's signed-in browser.
pub struct Person<'a> {
    pub server: &'a Server,
    pub cookie: String,
}

impl Server {
    pub fn new() -> Server {
        let folder = Folder::new();
        Server::open(folder)
    }

    pub fn open(folder: Folder) -> Server {
        let app = AppState::new(folder.0.clone(), folder.0.join("backups"), false).unwrap();
        Server { folder, router: api::router(app.clone()), app }
    }

    pub async fn request(
        &self,
        method: &str,
        path: &str,
        cookie: &str,
        body: Vec<u8>,
    ) -> (StatusCode, String, Vec<u8>) {
        let request = Request::builder()
            .method(method)
            .uri(format!("/api{path}"))
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::COOKIE, cookie)
            .body(Body::from(body))
            .unwrap();
        let response = self.router.clone().oneshot(request).await.unwrap();
        let status = response.status();
        let cookie = response.headers().get(header::SET_COOKIE).map(|c| c.to_str().unwrap().to_owned());
        let body = response.into_body().collect().await.unwrap().to_bytes().to_vec();
        (status, cookie.unwrap_or_default(), body)
    }

    pub async fn sign_in_through(&self, path: &str, body: Value) -> Person<'_> {
        let (status, cookie, body) = self.request("POST", path, "", body.to_string().into_bytes()).await;
        assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
        Person { server: self, cookie: cookie.split(';').next().unwrap().to_owned() }
    }

    pub async fn set_up(&self) -> Person<'_> {
        self.sign_in_through("/setup", json!({ "name": "Ada", "email": "ada@example.com", "password": PASSWORD })).await
    }

    pub async fn sign_in(&self, email: &str) -> Person<'_> {
        self.sign_in_through("/login", json!({ "email": email, "password": PASSWORD })).await
    }
}

impl Person<'_> {
    pub async fn try_call(&self, method: &str, path: &str, body: Value) -> (StatusCode, Value) {
        let (status, _, body) = self.server.request(method, path, &self.cookie, body.to_string().into_bytes()).await;
        (status, serde_json::from_slice(&body).unwrap_or(Value::Null))
    }

    pub async fn call(&self, method: &str, path: &str, body: Value) -> Value {
        let (status, value) = self.try_call(method, path, body).await;
        assert_eq!(status, StatusCode::OK, "{method} {path}: {value}");
        value
    }

    pub async fn get(&self, path: &str) -> Value {
        self.call("GET", path, json!(null)).await
    }

    /// Checks a request is refused, and that the reason mentions some words.
    pub async fn refused(&self, method: &str, path: &str, body: Value, status: StatusCode, words: &str) {
        let (found, value) = self.try_call(method, path, body).await;
        assert_eq!(found, status, "{method} {path}: {value}");
        let message = value["error"].as_str().unwrap_or_default();
        assert!(message.contains(words), "expected \"{words}\" in \"{message}\"");
    }

    pub async fn project(&self, key: &str) -> Value {
        self.call("POST", "/projects", json!({ "name": key, "key": key })).await;
        self.get(&format!("/projects/{key}")).await
    }

    pub async fn item(&self, project: &Value, fields: Value) -> Value {
        self.call("POST", &format!("/projects/{}/items", project["id"]), fields).await
    }

    pub async fn add_person(&self, name: &str, project: &Value, role: &str) -> i64 {
        let email = format!("{}@example.com", name.to_lowercase());
        let new = self.call("POST", "/users", json!({ "name": name, "email": email, "password": PASSWORD })).await;
        self.call("PUT", &format!("/projects/{}/members/{}", project["id"], new["id"]), json!({ "role": role })).await;
        new["id"].as_i64().unwrap()
    }
}
