//! Changing several work items together.

mod common;

use axum::http::StatusCode;
use common::Server;
use serde_json::{Value, json};

#[tokio::test]
async fn several_items_change_together() {
    let server = Server::new();
    let ada = server.set_up().await;
    let project = ada.project("WEB").await;
    let grace = ada.add_person("Grace", &project, "member").await;
    for name in ["Network", "Power"] {
        ada.call("POST", &format!("/projects/{}/labels", project["id"]), json!({ "name": name, "colour": "#2f6fc4" }))
            .await;
    }
    let labels = ada.get("/projects/WEB").await["labels"].clone();
    let (network, power) = (&labels[0]["id"], &labels[1]["id"]);
    let team = ada.call("POST", &format!("/projects/{}/teams", project["id"]), json!({ "name": "Cabling" })).await;
    let new_sprint = json!({ "name": "Sprint 1", "team_id": team["id"] });
    let sprint = ada.call("POST", &format!("/projects/{}/sprints", project["id"]), new_sprint).await;
    let first = ada.item(&project, json!({ "title": "Rack", "label_ids": [network] })).await;
    let second = ada.item(&project, json!({ "title": "Cable", "priority": "high" })).await;
    let untouched = ada.item(&project, json!({ "title": "Badge" })).await;

    let change = format!("/projects/{}/items/change", project["id"]);
    let body = json!({
        "item_ids": [first["id"], second["id"], second["id"]],
        "changes": { "priority": "high", "assignee_id": grace, "sprint_id": sprint["id"] },
        "add_label_ids": [power],
        "remove_label_ids": [network],
    });
    ada.call("POST", &change, body).await;

    for key in ["WEB-1", "WEB-2"] {
        let item = ada.get(&format!("/items/by-key/{key}")).await;
        assert_eq!((&item["priority"], &item["assignee_id"]), (&json!("high"), &json!(grace)));
        // A sprint brings its team with it, as when changing one item.
        assert_eq!((&item["sprint_id"], &item["team_id"]), (&sprint["id"], &team["id"]));
        assert_eq!(item["label_ids"], json!([power]));
    }
    // Only real changes are in the history: the second item was already high priority.
    let history = |item: &Value| -> Vec<String> {
        item["activity"].as_array().unwrap().iter().map(|line| line["field"].as_str().unwrap().to_owned()).collect()
    };
    assert!(history(&ada.get("/items/by-key/WEB-1").await).contains(&"priority".to_owned()));
    assert!(!history(&ada.get("/items/by-key/WEB-2").await).contains(&"priority".to_owned()));
    let badge = ada.get("/items/by-key/WEB-3").await;
    assert_eq!(badge["updated_at"], untouched["updated_at"]);
    assert_eq!((&badge["assignee_id"], &badge["label_ids"]), (&json!(null), &json!([])));

    let grace = server.sign_in("grace@example.com").await;
    let inbox = grace.get("/notifications").await;
    assert!(inbox.to_string().contains("WEB-1") && inbox.to_string().contains("WEB-2"));
}

#[tokio::test]
async fn all_change_or_none_do() {
    let server = Server::new();
    let ada = server.set_up().await;
    let project = ada.project("WEB").await;
    let other = ada.project("HR").await;
    ada.add_person("Vera", &project, "viewer").await;
    let first = ada.item(&project, json!({ "title": "Rack" })).await;
    let second = ada.item(&project, json!({ "title": "Cable", "start_date": "2027-03-01" })).await;
    let elsewhere = ada.item(&other, json!({ "title": "Training" })).await;
    let change = format!("/projects/{}/items/change", project["id"]);
    let wrong = StatusCode::UNPROCESSABLE_ENTITY;

    // The second starts after the new due date, so the first stays as it was too.
    let ids = json!([first["id"], second["id"]]);
    let early = json!({ "item_ids": ids, "changes": { "due_date": "2027-02-01" } });
    ada.refused("POST", &change, early, wrong, "because of WEB-2").await;
    assert_eq!(ada.get("/items/by-key/WEB-1").await["due_date"], json!(null));

    let mixed = json!({ "item_ids": [first["id"], elsewhere["id"]], "changes": { "priority": "low" } });
    ada.refused("POST", &change, mixed, StatusCode::NOT_FOUND, "work items").await;
    assert_eq!(ada.get("/items/by-key/WEB-1").await["priority"], "none");
    let labels = json!({ "item_ids": ids, "changes": { "label_ids": [] } });
    ada.refused("POST", &change, labels, wrong, "labels").await;
    let many: Vec<i64> = (1..=1001).collect();
    ada.refused("POST", &change, json!({ "item_ids": many }), wrong, "at most 1000").await;

    let vera = server.sign_in("vera@example.com").await;
    let body = json!({ "item_ids": ids, "changes": { "priority": "low" } });
    vera.refused("POST", &change, body, StatusCode::FORBIDDEN, "").await;
}
