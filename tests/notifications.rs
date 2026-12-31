//! Tests of following, mentions and the inbox.

mod common;

use axum::http::StatusCode;
use common::{Person, Server};
use project_hub::notifications::tell_about_due_dates;
use serde_json::{Value, json};

/// What is unread, newest first, as "kind who" for each entry.
async fn unread(person: &Person<'_>) -> Vec<String> {
    let entries = person.get("/notifications?unread=true").await;
    let describe = |entry: &Value| {
        format!("{} {}", entry["kind"].as_str().unwrap(), entry["user_name"].as_str().unwrap_or("nobody"))
    };
    entries.as_array().unwrap().iter().map(describe).collect()
}

async fn count(person: &Person<'_>) -> Value {
    person.get("/notifications/count").await["unread"].clone()
}

async fn read_all(person: &Person<'_>) {
    person.call("POST", "/notifications/read", json!({})).await;
    assert_eq!(count(person).await, 0);
}

fn names(followers: &Value) -> Vec<&str> {
    followers.as_array().unwrap().iter().map(|person| person["name"].as_str().unwrap()).collect()
}

#[tokio::test]
async fn people_hear_about_work_they_are_involved_in() {
    let server = Server::new();
    let ada = server.set_up().await;
    let project = ada.project("WEB").await;
    let mel_id = ada.add_person("Mel", &project, "member").await;
    ada.add_person("Sam", &project, "member").await;
    let mel = server.sign_in("mel@example.com").await;
    let sam = server.sign_in("sam@example.com").await;

    // Being given work, both when it is created and later on.
    let item = ada.item(&project, json!({ "title": "Fix the door", "assignee_id": mel_id })).await;
    let one = format!("/items/{}", item["id"]);
    assert_eq!(names(&item["followers"]), ["Ada", "Mel"]);
    assert_eq!(unread(&mel).await, ["assigned Ada"]);
    assert_eq!(unread(&ada).await, [""; 0], "people don't hear about what they did");
    ada.call("PATCH", &one, json!({ "assignee_id": null })).await;
    ada.call("PATCH", &one, json!({ "assignee_id": mel_id })).await;
    assert_eq!(unread(&mel).await, ["assigned Ada", "changed Ada", "assigned Ada"]);
    assert_eq!(count(&mel).await, 1, "the count is of work items");

    // Opening the work item is a chance to mark it as read.
    assert_eq!(mel.get("/items/by-key/WEB-1").await["is_unread"], true);
    mel.call("POST", "/notifications/read", json!({ "item_id": item["id"] })).await;
    assert_eq!(mel.get("/items/by-key/WEB-1").await["is_unread"], false);
    assert_eq!(count(&mel).await, 0);
    assert_eq!(mel.get("/notifications").await.as_array().unwrap().len(), 3);

    // Commenting makes someone a follower, and tells the others.
    sam.call("POST", &format!("{one}/comments"), json!({ "body": "Which door?" })).await;
    let entry = mel.get("/notifications?unread=true").await[0].clone();
    assert_eq!((&entry["comment"], &entry["item_key"]), (&json!("Which door?"), &json!("WEB-1")));
    mel.call("PATCH", &one, json!({ "priority": "high" })).await;
    assert_eq!(unread(&sam).await, ["changed Mel"]);
    assert_eq!(unread(&ada).await, ["changed Mel", "commented Sam"]);

    // Deleting a comment takes its words out of inboxes.
    let comment = ada.get("/items/by-key/WEB-1").await["comments"][0]["id"].clone();
    sam.call("DELETE", &format!("/comments/{comment}"), json!(null)).await;
    assert_eq!(unread(&ada).await, ["changed Mel"]);
}

#[tokio::test]
async fn people_choose_what_to_follow() {
    let server = Server::new();
    let ada = server.set_up().await;
    let project = ada.project("WEB").await;
    ada.add_person("Vic", &project, "viewer").await;
    let vic = server.sign_in("vic@example.com").await;
    let item = ada.item(&project, json!({ "title": "Fix the door" })).await;
    let one = format!("/items/{}", item["id"]);

    // Viewers can follow, though they can't change anything.
    vic.call("PUT", &format!("{one}/follow"), json!(null)).await;
    ada.call("PATCH", &one, json!({ "title": "Fix the front door" })).await;
    assert_eq!(unread(&vic).await, ["changed Ada"]);
    read_all(&vic).await;

    // Someone who stops is still told when they're mentioned, but isn't signed back up.
    vic.call("DELETE", &format!("{one}/follow"), json!(null)).await;
    ada.call("POST", &format!("{one}/comments"), json!({ "body": "@Vic is this right?" })).await;
    ada.call("PATCH", &one, json!({ "priority": "low" })).await;
    assert_eq!(unread(&vic).await, ["mentioned Ada"]);

    // Wiki pages work the same way.
    let page = ada.call("POST", &format!("/projects/{}/pages", project["id"]), json!({ "title": "Keys" })).await;
    let page_path = format!("/pages/{}", page["id"]);
    vic.call("PUT", &format!("{page_path}/follow"), json!(null)).await;
    read_all(&vic).await;
    ada.call("PATCH", &page_path, json!({ "title": "Keys", "body": "In the safe", "version": 1 })).await;
    assert_eq!(unread(&vic).await, ["changed Ada"]);
    let found = vic.get(&page_path).await;
    assert_eq!((names(&found["followers"]), &found["is_unread"]), (vec!["Ada", "Vic"], &json!(true)));
    vic.call("POST", "/notifications/read", json!({ "page_id": page["id"] })).await;
    assert_eq!(count(&vic).await, 0);
}

#[tokio::test]
async fn mentions_reach_people_once() {
    let server = Server::new();
    let ada = server.set_up().await;
    let project = ada.project("WEB").await;
    ada.add_person("Mel", &project, "member").await;
    ada.add_person("Sam", &project, "member").await;
    let mel = server.sign_in("mel@example.com").await;
    let sam = server.sign_in("sam@example.com").await;

    let item = ada.item(&project, json!({ "title": "Fix the door", "description": "Ask @mel" })).await;
    let one = format!("/items/{}", item["id"]);
    assert_eq!(unread(&mel).await, ["mentioned Ada"]);
    // Only people who weren't already named hear about an edit that way.
    ada.call("PATCH", &one, json!({ "description": "Ask @Mel or @Sam" })).await;
    assert_eq!(unread(&mel).await, ["changed Ada", "mentioned Ada"]);
    assert_eq!(unread(&sam).await, ["mentioned Ada"]);
    read_all(&mel).await;
    read_all(&sam).await;

    // A comment that mentions a follower tells them once, and editing it can add people.
    let comment = ada.call("POST", &format!("{one}/comments"), json!({ "body": "Thanks @Mel, @Ada" })).await;
    assert_eq!(unread(&mel).await, ["mentioned Ada"]);
    assert_eq!(unread(&ada).await, [""; 0]);
    read_all(&sam).await;
    let edit = json!({ "body": "Thanks @Mel and @Sam" });
    ada.call("PATCH", &format!("/comments/{}", comment["id"]), edit).await;
    assert_eq!(unread(&mel).await, ["mentioned Ada"]);
    assert_eq!(unread(&sam).await, ["mentioned Ada"]);

    // The same goes for the wiki.
    read_all(&mel).await;
    let new = json!({ "title": "Keys", "body": "Held by @Mel" });
    let page = ada.call("POST", &format!("/projects/{}/pages", project["id"]), new).await;
    ada.call(
        "PATCH",
        &format!("/pages/{}", page["id"]),
        json!({ "title": "Keys", "body": "Held by @Mel now", "version": 1 }),
    )
    .await;
    assert_eq!(unread(&mel).await, ["changed Ada", "mentioned Ada"]);
}

#[tokio::test]
async fn people_outside_a_project_hear_nothing() {
    let server = Server::new();
    let ada = server.set_up().await;
    let project = ada.project("WEB").await;
    let other = ada.project("OPS").await;
    let mel_id = ada.add_person("Mel", &project, "member").await;
    ada.add_person("Sam", &other, "member").await;
    let mel = server.sign_in("mel@example.com").await;
    let sam = server.sign_in("sam@example.com").await;
    let item = ada.item(&project, json!({ "title": "Secret", "assignee_id": mel_id, "description": "@Sam" })).await;
    let one = format!("/items/{}", item["id"]);
    assert_eq!(unread(&sam).await, [""; 0]);
    sam.refused("PUT", &format!("{one}/follow"), json!(null), StatusCode::NOT_FOUND, "not found").await;

    // Someone who leaves loses what was in their inbox, and hears no more.
    assert_eq!(count(&mel).await, 1);
    ada.call("DELETE", &format!("/projects/{}/members/{mel_id}", project["id"]), json!(null)).await;
    ada.call("PATCH", &one, json!({ "title": "Very secret" })).await;
    assert_eq!((count(&mel).await, unread(&mel).await), (json!(0), vec![]));
    assert_eq!(names(&ada.get("/items/by-key/WEB-1").await["followers"]), ["Ada"]);
}

#[tokio::test]
async fn people_are_told_once_when_work_is_nearly_due() {
    let server = Server::new();
    let ada = server.set_up().await;
    let project = ada.project("WEB").await;
    let ada_id = ada.get("/me").await["id"].clone();
    let day = |offset: i64| -> String {
        server.app.db().query_row("SELECT date('now', ? || ' days')", [offset], |row| row.get(0)).unwrap()
    };
    for (title, offset) in [("Yesterday", -1), ("Soon", 2), ("Later", 9)] {
        ada.item(&project, json!({ "title": title, "assignee_id": ada_id, "due_date": day(offset) })).await;
    }
    for _ in 0..2 {
        tell_about_due_dates(&server.app.db()).unwrap();
    }
    let found = ada.get("/notifications").await;
    assert_eq!(found.as_array().unwrap().len(), 1);
    assert_eq!((&found[0]["title"], &found[0]["due_date"]), (&json!("Soon"), &json!(day(2))));

    // It goes away if the date moves before they have read it.
    ada.call("PATCH", &format!("/items/{}", found[0]["item_id"]), json!({ "due_date": day(20) })).await;
    tell_about_due_dates(&server.app.db()).unwrap();
    assert_eq!(count(&ada).await, 0);
}
