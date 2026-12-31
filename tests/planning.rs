//! Tests for the wiki, timeline and estimates.

mod common;

use axum::http::StatusCode;
use common::{Person, Server};
use serde_json::{Value, json};

const WRONG: StatusCode = StatusCode::UNPROCESSABLE_ENTITY;

#[tokio::test]
async fn pages_keep_every_version_and_refuse_to_overwrite() {
    let server = Server::new();
    let ada = server.set_up().await;
    let project = ada.project("WEB").await;
    let item = ada.item(&project, json!({ "title": "Firewall" })).await;
    let pages = format!("/projects/{}/pages", project["id"]);
    let id = ada.call("POST", &pages, json!({ "title": "Racks", "body": "See WEB-1 and WEB-99" })).await["id"].clone();
    let path = format!("/pages/{id}");
    let edit = |body: &str, version: i64| json!({ "title": "Racks", "body": body, "version": version });

    ada.call("PATCH", &path, edit("Second", 1)).await;
    ada.refused("PATCH", &path, edit("Lost", 1), StatusCode::CONFLICT, "Someone else").await;
    let page = ada.get(&path).await;
    assert_eq!((&page["body"], &page["version"]), (&json!("Second"), &json!(2)));
    assert_eq!(page["versions"].as_array().unwrap().len(), 2);
    assert_eq!(ada.get(&format!("{path}/versions/1")).await["body"], "See WEB-1 and WEB-99");

    // The link from the work item follows what the page says now.
    let linked = async || ada.get(&format!("/items/by-key/{}", item["key"].as_str().unwrap())).await["pages"].clone();
    assert_eq!(linked().await, json!([]));
    ada.call("PATCH", &path, edit("WEB-1", 2)).await;
    assert_eq!(linked().await[0]["title"], "Racks");
    assert_eq!(ada.get(&format!("{pages}?q=web-1")).await.as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn pages_form_a_tree_without_loops() {
    let server = Server::new();
    let ada = server.set_up().await;
    let project = ada.project("WEB").await;
    let pages = format!("/projects/{}/pages", project["id"]);
    let top = ada.call("POST", &pages, json!({ "title": "Top" })).await["id"].clone();
    let below = ada.call("POST", &pages, json!({ "title": "Below", "parent_id": top })).await["id"].clone();
    let path = format!("/pages/{top}");
    let edit = json!({ "title": "Top", "body": "", "version": 1, "parent_id": below });
    ada.refused("PATCH", &path, edit, WRONG, "underneath itself").await;
    ada.call("DELETE", &path, json!(null)).await;
    assert_eq!(ada.get(&format!("/pages/{below}")).await["parent_id"], json!(null));
}

async fn dates(ada: &Person<'_>, key: &str) -> (Value, Value) {
    let item = ada.get(&format!("/items/by-key/{key}")).await;
    (item["start_date"].clone(), item["due_date"].clone())
}

#[tokio::test]
async fn scheduling_follows_dependencies_and_working_hours() {
    let server = Server::new();
    let ada = server.set_up().await;
    let project = ada.project("WEB").await;
    // Friday 8 January 2027 has 7 hours, so 8 hours of work ends on Monday.
    let a = ada.item(&project, json!({ "title": "A", "hours": 8 })).await;
    let b = ada.item(&project, json!({ "title": "B", "hours": 15 })).await;
    let c = ada.item(&project, json!({ "title": "C", "start_date": "2027-01-08", "due_date": "2027-01-11" })).await;
    ada.item(&project, json!({ "title": "Left alone" })).await;
    let wait = |item: &Value, other: &Value| format!("/items/{}/waits-for/{}", item["id"], other["id"]);
    ada.call("PUT", &wait(&b, &a), json!(null)).await;
    ada.call("PUT", &wait(&c, &b), json!(null)).await;
    ada.refused("PUT", &wait(&a, &c), json!(null), WRONG, "each other").await;
    ada.refused("PUT", &wait(&a, &a), json!(null), WRONG, "each other").await;

    let schedule = format!("/projects/{}/schedule", project["id"]);
    let request = json!({ "item_ids": [a["id"], b["id"]], "from": "2027-01-08" });
    assert_eq!(ada.call("POST", &schedule, request).await["changed"], 3);
    let expected = |start: &str, due: &str| (json!(start), json!(due));
    assert_eq!(dates(&ada, "WEB-1").await, expected("2027-01-08", "2027-01-11"));
    assert_eq!(dates(&ada, "WEB-2").await, expected("2027-01-12", "2027-01-13"));
    // C covered two working days before, and still does.
    assert_eq!(dates(&ada, "WEB-3").await, expected("2027-01-14", "2027-01-15"));
    assert_eq!(dates(&ada, "WEB-4").await, (json!(null), json!(null)));
    assert_eq!(ada.call("POST", &schedule, json!({})).await["changed"], 0);
}

#[tokio::test]
async fn estimates_add_up_and_become_work_items() {
    let server = Server::new();
    let ada = server.set_up().await;
    let project = ada.project("WEB").await;
    let engineer = json!({ "name": "Network Engineer", "hourly_rate": 5_500, "day_rate": 40_000 });
    let engineer_id = ada.call("POST", "/skills", engineer).await["id"].clone();
    let architect = ada.call("POST", "/skills", json!({ "name": "Architect", "day_rate": 74_000 })).await["id"].clone();
    let estimates = format!("/projects/{}/estimates", project["id"]);
    let id = ada.call("POST", &estimates, json!({ "name": "Server room" })).await["id"].clone();
    let path = format!("/estimates/{id}");
    let lines = format!("{path}/lines");
    let firewall = json!({ "phase": "Install", "task": "Install a firewall into a rack", "basis": "Last job",
                           "quantity": 3, "hours_each": 2, "skill_id": engineer_id });
    let line = ada.call("POST", &lines, firewall.clone()).await["id"].clone();
    ada.call("POST", &lines, json!({ "task": "Design", "quantity": 1, "hours_each": 37, "skill_id": architect })).await;
    ada.call("POST", &lines, json!({ "task": "Tidy up", "quantity": 1, "hours_each": 1 })).await;

    // 6 hours at £55 is £330. 37 hours is five typical days, at £740 each.
    let estimate = ada.get(&path).await;
    assert_eq!((&estimate["hours"], &estimate["cost"]), (&json!(44.0), &json!(33_000 + 370_000)));
    assert_eq!(estimate["lines_without_rate"], 1);
    assert_eq!(estimate["lines"][1]["rate_type"], "day");
    let engineer_total =
        &estimate["by_skill"].as_array().unwrap().iter().find(|s| s["name"] == "Network Engineer").unwrap()["cost"];
    assert_eq!(*engineer_total, 33_000);

    // New rates only apply when someone asks for them, or changes the kind of rate.
    let dearer = json!({ "name": "Network Engineer", "hourly_rate": 6_000, "day_rate": 40_000 });
    ada.call("PATCH", &format!("/skills/{engineer_id}"), dearer).await;
    let mut renamed = firewall.clone();
    renamed["rate_type"] = json!("hour");
    renamed["task"] = json!("Fit firewall");
    ada.call("PATCH", &format!("/estimate-lines/{line}"), renamed).await;
    assert_eq!(ada.get(&path).await["lines"][0]["cost"], 33_000);
    ada.call("POST", &format!("{path}/refresh-rates"), json!(null)).await;
    assert_eq!(ada.get(&path).await["lines"][0]["cost"], 36_000);

    ada.refused("POST", &format!("{path}/create-items"), json!(null), StatusCode::CONFLICT, "Approve").await;
    ada.call("POST", &format!("{path}/approve"), json!(null)).await;
    ada.refused("POST", &lines, firewall, StatusCode::CONFLICT, "approved").await;
    ada.refused("DELETE", &format!("/skills/{engineer_id}"), json!(null), StatusCode::CONFLICT, "Estimates use").await;
    assert_eq!(ada.call("POST", &format!("{path}/create-items"), json!(null)).await["created"], 3);
    ada.refused("POST", &format!("{path}/create-items"), json!(null), StatusCode::CONFLICT, "already").await;

    let task = ada.get("/items/by-key/WEB-3").await;
    assert_eq!(task["title"], "Fit firewall (× 3)");
    assert_eq!((&task["hours"], &task["skill_id"]), (&json!(6.0), &engineer_id));
    let phase = ada.get("/items/by-key/WEB-2").await;
    assert_eq!((&phase["title"], &phase["id"]), (&json!("Install"), &task["parent_id"]));

    // Time recorded on the work item shows up against the estimate.
    let time = format!("/items/{}/time", task["id"]);
    ada.call("POST", &time, json!({ "day": "2027-01-04", "hours": 7.25 })).await;
    ada.refused("POST", &time, json!({ "day": "2027-01-04", "hours": 25 }), WRONG, "24").await;
    assert_eq!(ada.get(&path).await["lines"][0]["hours_spent"], 7.25);
}

#[tokio::test]
async fn rates_are_hidden_from_viewers() {
    let server = Server::new();
    let ada = server.set_up().await;
    let project = ada.project("WEB").await;
    ada.call("POST", "/skills", json!({ "name": "Engineer", "hourly_rate": 5_500 })).await;
    let estimates = format!("/projects/{}/estimates", project["id"]);
    let id = ada.call("POST", &estimates, json!({ "name": "Server room" })).await["id"].clone();
    ada.add_person("Vic", &project, "viewer").await;
    ada.add_person("Mel", &project, "member").await;
    let vic = server.sign_in("vic@example.com").await;
    let mel = server.sign_in("mel@example.com").await;
    for path in [&estimates, &format!("/estimates/{id}")] {
        vic.refused("GET", path, json!(null), StatusCode::FORBIDDEN, "member").await;
    }
    assert!(!vic.get("/skills").await.to_string().contains("rate"));
    vic.refused("POST", "/library", json!({ "task": "x", "hours_each": 1 }), StatusCode::FORBIDDEN, "library").await;
    mel.refused("POST", &format!("/estimates/{id}/approve"), json!(null), StatusCode::FORBIDDEN, "admin").await;
    mel.refused("PATCH", "/settings", json!({ "currency": "EUR" }), StatusCode::FORBIDDEN, "administrator").await;

    let task = mel.call("POST", "/library", json!({ "task": "Fit rack", "hours_each": 4 })).await["id"].clone();
    ada.refused("POST", "/library", json!({ "task": "fit RACK", "hours_each": 4 }), StatusCode::CONFLICT, "already")
        .await;
    ada.call("DELETE", &format!("/library/{task}"), json!(null)).await;
}

#[tokio::test]
async fn working_hours_must_make_sense() {
    let server = Server::new();
    let ada = server.set_up().await;
    let project = ada.project("WEB").await;
    assert_eq!(project["working_hours"], json!([7.5, 7.5, 7.5, 7.5, 7, 0, 0]));
    let path = format!("/projects/{}", project["id"]);
    ada.refused("PATCH", &path, json!({ "working_hours": [0, 0, 0, 0, 0, 0, 0] }), WRONG, "at least one").await;
    ada.call("PATCH", &path, json!({ "working_hours": [8, 8, 8, 8, 8, 0, 0] })).await;
    assert_eq!(ada.get("/projects/WEB").await["working_hours"][4], 8.0);
}

/// Someone who installed the first version must keep their data when they upgrade.
#[tokio::test]
async fn data_from_the_first_version_is_upgraded() {
    let folder = common::Folder::new();
    std::fs::create_dir_all(&folder.0).unwrap();
    let old = rusqlite::Connection::open(folder.0.join("data.db")).unwrap();
    old.execute_batch(include_str!("../src/schema/1-core-planning.sql")).unwrap();
    old.execute_batch(
        "PRAGMA user_version = 1;
         INSERT INTO projects (name, key, created_at) VALUES ('Old', 'OLD', '2026-12-30T00:00:00Z');
         INSERT INTO skills (name) VALUES ('Engineer');
         INSERT INTO users (name, email, password_hash, is_admin, created_at)
             VALUES ('Old Hand', 'old@example.com', 'none', 1, '2026-12-30T00:00:00Z');
         INSERT INTO states (project_id, name, category, position) VALUES (1, 'To do', 'todo', 0);
         INSERT INTO teams (project_id, name) VALUES (1, 'Team');
         INSERT INTO items (project_id, number, title, rank, state_id, team_id, assignee_id, created_by, created_at, updated_at)
             VALUES (1, 1, 'Old work', 1, 1, 1, 1, 1, '2026-12-30T00:00:00Z', '2026-12-30T00:00:00Z');",
    )
    .unwrap();
    drop(old);
    let server = Server::open(folder);

    // The data as it was is kept, in the form that restoring expects.
    let backups: Vec<_> = std::fs::read_dir(server.folder.0.join("backups")).unwrap().map(|f| f.unwrap()).collect();
    assert_eq!(backups.len(), 1);
    let mut archive = tar::Archive::new(std::fs::File::open(backups[0].path()).unwrap());
    let restored = common::Folder::new();
    archive.unpack(&restored.0).unwrap();
    let copy = rusqlite::Connection::open(restored.0.join("data.db")).unwrap();
    assert_eq!(project_hub::db::schema_version(&copy).unwrap(), 1);

    // The old account's password is unknown here, so give it one the way a person can't.
    let hash = project_hub::auth::hash_password(common::PASSWORD).unwrap();
    server.app.db().execute("UPDATE users SET password_hash = ?", [hash]).unwrap();
    let ada = server.sign_in("old@example.com").await;
    // People already involved in something follow it.
    assert_eq!(ada.get("/items/by-key/OLD-1").await["followers"][0]["name"], "Old Hand");
    assert_eq!(ada.get("/projects/OLD").await["working_hours"][4], 7.0);
    assert_eq!(ada.get("/skills").await[0]["hourly_rate"], json!(null));
}
