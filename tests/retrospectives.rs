//! Retrospective boards.

mod common;

use axum::http::StatusCode;
use common::{Person, Server};
use serde_json::{Value, json};

async fn sprint(person: &Person<'_>, project: &Value) -> String {
    let fields = json!({ "name": "Sprint 1", "start_date": "2027-01-04", "end_date": "2027-01-15" });
    format!("/sprints/{}", person.call("POST", &format!("/projects/{}/sprints", project["id"]), fields).await["id"])
}

async fn add(person: &Person<'_>, sprint: &str, list: &str, text: &str) -> String {
    let card = person.call("POST", &format!("{sprint}/retrospective"), json!({ "list": list, "text": text })).await;
    format!("/retro-cards/{}", card["id"])
}

/// Each card as "list text", in order.
async fn cards(person: &Person<'_>, sprint: &str) -> Vec<String> {
    let cards = person.get(&format!("{sprint}/retrospective")).await;
    let describe = |card: &Value| format!("{} {}", card["list"].as_str().unwrap(), card["text"].as_str().unwrap());
    let mut found: Vec<String> = cards.as_array().unwrap().iter().map(describe).collect();
    // Sorting by list alone keeps the order within each one.
    found.sort_by_key(|card| card.split(' ').next().unwrap().to_owned());
    found
}

#[tokio::test]
async fn people_add_and_move_cards_but_keep_their_own_words() {
    let server = Server::new();
    let ada = server.set_up().await;
    let project = ada.project("WEB").await;
    ada.add_person("Bob", &project, "member").await;
    ada.add_person("Vic", &project, "viewer").await;
    let sprint = sprint(&ada, &project).await;
    let board = format!("{sprint}/retrospective");
    let early = json!({ "list": "good", "text": "Too soon" });
    ada.refused("POST", &board, early, StatusCode::CONFLICT, "once the sprint starts").await;
    ada.call("POST", &format!("{sprint}/start"), json!({})).await;

    let first = add(&ada, &sprint, "good", "Racks came early").await;
    add(&ada, &sprint, "good", "Good handover").await;
    let bob = server.sign_in("bob@example.com").await;
    let late = add(&bob, &sprint, "bad", "Cables were late").await;
    ada.refused(
        "POST",
        &board,
        json!({ "list": "other", "text": "?" }),
        StatusCode::UNPROCESSABLE_ENTITY,
        "list in a retro",
    )
    .await;

    bob.call("PATCH", &first, json!({ "position": 1 })).await;
    assert_eq!(cards(&ada, &sprint).await, ["bad Cables were late", "good Good handover", "good Racks came early"]);
    bob.call("PATCH", &late, json!({ "list": "action" })).await;
    bob.call("PATCH", &late, json!({ "text": "Order cables sooner" })).await;
    bob.call("PATCH", &first, json!({ "list": "action", "position": 0 })).await;
    let expected = ["action Racks came early", "action Order cables sooner", "good Good handover"];
    assert_eq!(cards(&ada, &sprint).await, expected);

    let words = "Only the person who wrote";
    bob.refused("PATCH", &first, json!({ "text": "No" }), StatusCode::FORBIDDEN, words).await;
    bob.refused("DELETE", &first, json!(null), StatusCode::FORBIDDEN, words).await;
    ada.call("DELETE", &late, json!(null)).await;
    let vic = server.sign_in("vic@example.com").await;
    assert_eq!(vic.try_call("GET", &board, json!(null)).await.0, StatusCode::FORBIDDEN);

    // It stays open after the sprint, which is when most teams hold one.
    ada.call("POST", &format!("{sprint}/complete"), json!({})).await;
    add(&bob, &sprint, "bad", "Ran over").await;
}

#[tokio::test]
async fn an_action_becomes_one_work_item() {
    let server = Server::new();
    let ada = server.set_up().await;
    let (project, secret) = (ada.project("WEB").await, ada.project("SEC").await);
    let bob = ada.add_person("Bob", &project, "member").await;
    let sprint = sprint(&ada, &project).await;
    ada.call("POST", &format!("{sprint}/start"), json!({})).await;
    let card = add(&ada, &sprint, "bad", "Book the lift").await;
    let make = format!("{card}/item");
    let fields = json!({ "title": "Book the lift", "type": "task", "assignee_id": bob });
    ada.refused("POST", &make, fields.clone(), StatusCode::UNPROCESSABLE_ENTITY, "Move the card").await;
    ada.call("PATCH", &card, json!({ "list": "action" })).await;
    let item = ada.call("POST", &make, fields.clone()).await;
    assert_eq!((&item["title"], &item["assignee_id"]), (&json!("Book the lift"), &json!(bob)));
    ada.refused("POST", &make, fields.clone(), StatusCode::CONFLICT, "already has").await;

    let board = format!("{sprint}/retrospective");
    let found = ada.get(&board).await;
    assert_eq!((&found[0]["item_key"], &found[0]["state_name"]), (&json!("WEB-1"), &json!("Backlog")));
    let bob = server.sign_in("bob@example.com").await;
    assert_eq!(bob.get("/notifications/count").await["unread"], 1, "the person it is for is told");

    // A deleted one can be made again. One that moves to another project isn't named here.
    let path = format!("/items/{}", item["id"]);
    ada.call("DELETE", &path, json!(null)).await;
    assert_eq!(ada.get(&board).await[0]["is_made"], false);
    let item = ada.call("POST", &make, fields).await;
    ada.call("POST", &format!("/items/{}/transfer", item["id"]), json!({ "project_id": secret["id"] })).await;
    let found = bob.get(&board).await;
    assert_eq!((&found[0]["is_made"], &found[0]["item_key"]), (&json!(true), &json!(null)));
}
