//! Each project's dashboard: adding, changing, moving and removing its panels.

mod common;

use axum::http::StatusCode;
use common::{Person, Server};
use serde_json::{Value, json};

const WRONG: StatusCode = StatusCode::UNPROCESSABLE_ENTITY;

async fn kinds(person: &Person<'_>) -> Vec<String> {
    let project = person.get("/projects/WEB").await;
    project["panels"].as_array().unwrap().iter().map(|panel| panel["kind"].as_str().unwrap().to_owned()).collect()
}

#[tokio::test]
async fn members_choose_what_the_dashboard_shows() {
    let server = Server::new();
    let ada = server.set_up().await;
    let project = ada.project("WEB").await;
    ada.add_person("Mel", &project, "member").await;
    ada.add_person("Vic", &project, "viewer").await;
    let mel = server.sign_in("mel@example.com").await;
    let vic = server.sign_in("vic@example.com").await;
    let add = format!("/projects/{}/panels", project["id"]);
    assert_eq!(kinds(&vic).await, ["numbers", "flow", "times", "count", "list"]);

    let new = json!({ "kind": "times", "title": " How long ", "is_wide": true, "settings": { "days": 180, "measure": "lead" } });
    let id = mel.call("POST", &add, new).await["id"].clone();
    let panel = ada.get("/projects/WEB").await["panels"][5].clone();
    let expected = json!({ "id": id, "kind": "times", "title": "How long", "is_wide": true, "settings": { "days": 180, "measure": "lead" } });
    assert_eq!(panel, expected);

    let path = format!("/panels/{id}");
    mel.call("PATCH", &path, json!({ "kind": "milestones", "settings": {} })).await;
    mel.call("POST", &format!("{path}/move"), json!({ "before_id": project["panels"][1]["id"] })).await;
    assert_eq!(kinds(&vic).await, ["numbers", "milestones", "flow", "times", "count", "list"]);
    mel.call("POST", &format!("{path}/move"), json!({ "before_id": null })).await;
    assert_eq!(kinds(&vic).await.last().unwrap(), "milestones");

    // Viewers can look, but not change it.
    let panel = json!({ "kind": "flow", "settings": {} });
    vic.refused("POST", &add, panel.clone(), StatusCode::FORBIDDEN, "").await;
    vic.refused("PATCH", &path, panel.clone(), StatusCode::FORBIDDEN, "").await;
    vic.refused("POST", &format!("{path}/move"), json!({}), StatusCode::FORBIDDEN, "").await;
    vic.refused("DELETE", &path, json!(null), StatusCode::FORBIDDEN, "").await;
    mel.call("DELETE", &path, json!(null)).await;
    assert_eq!(kinds(&vic).await, ["numbers", "flow", "times", "count", "list"]);
    mel.refused("DELETE", &path, json!(null), StatusCode::NOT_FOUND, "panel").await;

    for _ in 5..30 {
        mel.call("POST", &add, panel.clone()).await;
    }
    mel.refused("POST", &add, panel, StatusCode::CONFLICT, "at most 30").await;
}

#[tokio::test]
async fn panels_only_show_what_the_whole_project_can_see() {
    let server = Server::new();
    let ada = server.set_up().await;
    let (project, other) = (ada.project("WEB").await, ada.project("OPS").await);
    let add = format!("/projects/{}/panels", project["id"]);
    let view = async |project: &Value, is_shared: bool| {
        let new = json!({ "name": "Mine", "filters": { "text": "", "rules": [] }, "is_shared": is_shared });
        ada.call("POST", &format!("/projects/{}/views", project["id"]), new).await["id"].clone()
    };
    let shared = json!({ "kind": "list", "settings": { "list": "view", "view_id": view(&project, true).await } });
    ada.call("POST", &add, shared).await;
    ada.call("POST", &add, json!({ "kind": "flow", "settings": { "team_id": project["teams"][0]["id"] } })).await;

    for (kind, settings, words) in [
        ("pie", json!({}), "kind of panel"),
        ("flow", json!({ "days": 7 }), "30, 90"),
        ("flow", json!({ "team_id": other["teams"][0]["id"] }), "team"),
        ("count", json!({ "group": "mood" }), "count work"),
        ("list", json!({ "list": "view" }), "which view"),
        ("list", json!({ "list": "view", "view_id": view(&project, false).await }), "shared"),
        ("list", json!({ "list": "view", "view_id": view(&other, true).await }), "shared"),
        ("times", json!({ "measure": "guess" }), "time work"),
    ] {
        ada.refused("POST", &add, json!({ "kind": kind, "settings": settings }), WRONG, words).await;
    }
    ada.refused("POST", &add, json!({ "kind": "flow", "title": "x".repeat(101), "settings": {} }), WRONG, "100").await;
}
