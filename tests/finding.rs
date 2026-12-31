//! Saved views, and searching every project at once.

mod common;

use axum::http::StatusCode;
use common::Server;
use serde_json::{Value, json};

fn names(list: &Value, field: &str) -> Vec<String> {
    list.as_array().unwrap().iter().map(|row| row[field].as_str().unwrap().to_owned()).collect()
}

#[tokio::test]
async fn views_are_private_until_shared() {
    let server = Server::new();
    let ada = server.set_up().await;
    let project = ada.project("WEB").await;
    ada.add_person("Grace", &project, "member").await;
    ada.add_person("Vera", &project, "viewer").await;
    let (grace, vera) = (server.sign_in("grace@example.com").await, server.sign_in("vera@example.com").await);
    let views = format!("/projects/{}/views", project["id"]);
    let filters = json!({ "text": "rack", "rules": [
        { "field": "assignee", "is_not": false, "values": ["me"] },
        { "field": "due_date", "is_not": true, "values": ["none", "2027-01-01..2027-01-31"] },
    ] });

    // A private view is only there for the person who made it, even for an administrator.
    let mine = grace.call("POST", &views, json!({ "name": " My racks ", "filters": filters })).await;
    let mine = format!("/views/{}", mine["id"]);
    let seen = grace.get("/projects/WEB").await["views"].clone();
    assert_eq!(names(&seen, "name"), ["My racks"]);
    assert_eq!(seen[0]["filters"], filters);
    assert_eq!(seen[0]["is_shared"], false);
    assert_eq!(ada.get("/projects/WEB").await["views"], json!([]));
    ada.refused("PATCH", &mine, json!({ "name": "Peek" }), StatusCode::NOT_FOUND, "view").await;
    ada.refused("DELETE", &mine, json!(null), StatusCode::NOT_FOUND, "view").await;

    // Once shared, everyone sees it, and only its owner or a project admin can change it.
    grace.call("PATCH", &mine, json!({ "is_shared": true })).await;
    let seen = vera.get("/projects/WEB").await["views"].clone();
    assert_eq!(seen[0]["user_name"], "Grace");
    assert_eq!(seen[0]["filters"], filters);
    vera.refused("PATCH", &mine, json!({ "name": "Mine now" }), StatusCode::FORBIDDEN, "").await;
    ada.call(
        "PUT",
        &format!("/projects/{}/members/{}", project["id"], seen[0]["user_id"]),
        json!({ "role": "viewer" }),
    )
    .await;
    grace.refused("DELETE", &mine, json!(null), StatusCode::FORBIDDEN, "").await;
    ada.call("PATCH", &mine, json!({ "name": "Racks", "filters": { "text": "", "rules": [] } })).await;
    let seen = grace.get("/projects/WEB").await["views"].clone();
    assert_eq!((&seen[0]["name"], &seen[0]["filters"]["text"]), (&json!("Racks"), &json!("")));
    ada.call("DELETE", &mine, json!(null)).await;

    // Viewers keep their own, but don't choose what everyone sees.
    let own = vera.call("POST", &views, json!({ "name": "Late", "filters": filters })).await;
    let own = format!("/views/{}", own["id"]);
    vera.refused("PATCH", &own, json!({ "is_shared": true }), StatusCode::FORBIDDEN, "").await;
    let shared = json!({ "name": "All", "filters": filters, "is_shared": true });
    vera.refused("POST", &views, shared, StatusCode::FORBIDDEN, "").await;
    vera.call("DELETE", &own, json!(null)).await;
}

#[tokio::test]
async fn views_are_checked() {
    let server = Server::new();
    let ada = server.set_up().await;
    let project = ada.project("WEB").await;
    let views = format!("/projects/{}/views", project["id"]);
    let view = |name: &str, field: &str, value: String| json!({ "name": name, "filters": { "text": "", "rules": [{ "field": field, "is_not": false, "values": [value] }] } });
    let wrong = StatusCode::UNPROCESSABLE_ENTITY;
    ada.refused("POST", &views, view(" ", "type", "bug".into()), wrong, "name").await;
    ada.refused("POST", &views, view("Long", "type", "x".repeat(20_000)), wrong, "too many").await;
    assert_eq!(ada.try_call("POST", &views, view("Odd", "password", "x".into())).await.0, wrong);

    ada.add_person("Grace", &project, "member").await;
    let other = ada.project("HR").await;
    let grace = server.sign_in("grace@example.com").await;
    let elsewhere = format!("/projects/{}/views", other["id"]);
    let (status, _) = grace.try_call("POST", &elsewhere, view("Mine", "type", "bug".into())).await;
    assert!(status == StatusCode::FORBIDDEN || status == StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn searching_covers_every_project_someone_can_open() {
    let server = Server::new();
    let ada = server.set_up().await;
    let web = ada.project("WEB").await;
    let hr = ada.project("HR").await;
    ada.add_person("Grace", &web, "viewer").await;
    let grace = server.sign_in("grace@example.com").await;

    let described = json!({ "title": "Order parts", "description": "Rails for the\n\nfirewall RACK, 100% steel" });
    ada.item(&web, described).await;
    let second = ada.item(&web, json!({ "title": "Mount the firewall in the rack" })).await;
    ada.item(&hr, json!({ "title": "Firewall rack training" })).await;
    let page = json!({ "title": "Site guide", "body": "The rack holds the firewall." });
    ada.call("POST", &format!("/projects/{}/pages", web["id"]), page).await;
    ada.call(
        "POST",
        &format!("/items/{}/comments", second["id"]),
        json!({ "body": "Which rack? The firewall is heavy." }),
    )
    .await;

    // Words can be in any order, and titles come before descriptions.
    let found = grace.get("/search?q=rack%20FIREWALL").await;
    assert_eq!(names(&found["items"], "key"), ["WEB-2", "WEB-1"]);
    assert_eq!(found["items"][1]["text"], "Rails for the firewall RACK, 100% steel");
    assert_eq!(names(&found["pages"], "title"), ["Site guide"]);
    assert_eq!(names(&found["comments"], "key"), ["WEB-2"]);
    assert_eq!(found["comments"][0]["user_name"], "Ada");
    assert_eq!(found["has_more"], false);
    assert_eq!(names(&ada.get("/search?q=rack%20firewall").await["items"], "key").len(), 3);

    // What was typed is plain text, and a number finds its work item first.
    assert_eq!(names(&grace.get("/search?q=100%25").await["items"], "key"), ["WEB-1"]);
    assert_eq!(grace.get("/search?q=r_ck").await["items"], json!([]));
    for number in 4..=12 {
        ada.item(&web, json!({ "title": format!("Job {number}") })).await;
    }
    assert_eq!(names(&grace.get("/search?q=web-1").await["items"], "key")[0], "WEB-1");
    assert_eq!(grace.get("/search?q=hr-1").await["items"], json!([]));
    assert_eq!(grace.get("/search?q=%20").await["items"], json!([]));

    for number in 0..21 {
        ada.item(&web, json!({ "title": format!("Cable {number}") })).await;
    }
    let found = grace.get("/search?q=cable").await;
    assert_eq!((found["items"].as_array().unwrap().len(), &found["has_more"]), (20, &json!(true)));
}
