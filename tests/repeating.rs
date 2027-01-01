//! Templates, repeating work, and links between work items.

mod common;

use axum::http::StatusCode;
use chrono::{Days, NaiveDate, Utc};
use common::{Person, Server};
use project_hub::api::repeats::create_due;
use serde_json::{Value, json};

const WRONG: StatusCode = StatusCode::UNPROCESSABLE_ENTITY;

fn in_days(days: u64) -> NaiveDate {
    Utc::now().date_naive() + Days::new(days)
}

async fn add(person: &Person<'_>, project: &Value, what: &str, body: Value) -> Value {
    person.call("POST", &format!("/projects/{}/{what}", project["id"]), body).await["id"].clone()
}

async fn items(person: &Person<'_>, project: &Value) -> Vec<Value> {
    person.get(&format!("/projects/{}/items", project["id"])).await.as_array().unwrap().clone()
}

#[tokio::test]
async fn new_work_can_start_from_a_template() {
    let server = Server::new();
    let ada = server.set_up().await;
    let project = ada.project("WEB").await;
    let other = ada.project("HR").await;
    let grace_id = ada.add_person("Grace", &project, "member").await;
    ada.add_person("Vic", &project, "viewer").await;
    let grace = server.sign_in("grace@example.com").await;
    let vic = server.sign_in("vic@example.com").await;
    let visit = json!({ "name": "Site visit", "base": "task", "icon": "pin", "colour": "teal" });
    let visit = add(&ada, &project, "types", visit).await;
    let urgent = add(&ada, &project, "labels", json!({ "name": "Urgent", "colour": "#ff0000" })).await;
    let onsite = add(&ada, &project, "labels", json!({ "name": "On site", "colour": "#00ff00" })).await;
    let site = add(&ada, &project, "fields", json!({ "name": "Site", "kind": "text" })).await.to_string();
    let room = add(&ada, &project, "fields", json!({ "name": "Room", "kind": "text" })).await.to_string();

    let details = json!({
        "work_type_id": visit, "title": "Visit ", "description": "## Before you go\n- [ ] Book parking",
        "assignee_id": grace_id, "label_ids": [onsite], "hours": 3, "points": null, "priority": "high",
        "field_values": { &site: "Leeds", &room: "1" },
    });
    let body = |name: &str| json!({ "name": name, "details": details });
    let path = format!("/projects/{}/templates", project["id"]);
    let template = grace.call("POST", &path, body("Site visit")).await["id"].clone();
    let listed = ada.get("/projects/WEB").await["templates"][0].clone();
    assert_eq!((&listed["type"], &listed["work_type_id"], &listed["title"]), (&json!("task"), &visit, &json!("Visit")));

    // What someone chooses wins over the template, and labels and fields are put together.
    let chosen = json!({
        "template_id": template, "title": "Visit York", "label_ids": [urgent], "priority": "low",
        "field_values": { &site: "York" },
    });
    let item = ada.item(&project, chosen).await;
    assert_eq!((&item["title"], &item["work_type_id"]), (&json!("Visit York"), &visit));
    assert_eq!((&item["priority"], &item["hours"]), (&json!("low"), &json!(3.0)));
    assert_eq!((&item["assignee_id"], &item["label_ids"]), (&json!(grace_id), &json!([urgent, onsite])));
    assert_eq!(item["field_values"], json!({ &site: "York", &room: "1" }));
    assert!(item["description"].as_str().unwrap().contains("Book parking"));
    assert_eq!(grace.get("/notifications").await[0]["kind"], "assigned");
    let bug = ada.item(&project, json!({ "template_id": template, "title": "Leak", "type": "bug" })).await;
    assert_eq!((&bug["type"], &bug["work_type_id"]), (&json!("bug"), &json!(null)));

    // Who can do what, and mistakes.
    vic.refused("POST", &path, body("Mine"), StatusCode::FORBIDDEN, "").await;
    grace.refused("POST", &path, body("SITE VISIT"), StatusCode::CONFLICT, "in use").await;
    for (details, words) in [
        (json!({ "due_date": "2027-01-01" }), "can't set due_date"),
        (json!({ "label_ids": [999] }), "label isn't available"),
        (json!({ "field_values": { "999": "x" } }), "field isn't available"),
        (json!({ "priority": "odd" }), "priority"),
    ] {
        grace.refused("POST", &path, json!({ "name": "Odd", "details": details }), WRONG, words).await;
    }
    let elsewhere = format!("/projects/{}/items", other["id"]);
    let from_here = json!({ "template_id": template, "title": "X" });
    ada.refused("POST", &elsewhere, from_here, StatusCode::NOT_FOUND, "template").await;

    // Things that are deleted or change after the template was made are left out, and it still works.
    ada.call("DELETE", &format!("/labels/{onsite}"), json!(null)).await;
    ada.call("DELETE", &format!("/types/{visit}"), json!(null)).await;
    ada.call("DELETE", &format!("/fields/{room}"), json!(null)).await;
    ada.call("PATCH", &format!("/users/{grace_id}"), json!({ "is_active": false })).await;
    let item = ada.item(&project, json!({ "template_id": template, "title": "Visit Hull" })).await;
    assert_eq!((&item["type"], &item["label_ids"]), (&json!("task"), &json!([])));
    assert_eq!((&item["assignee_id"], &item["field_values"]), (&json!(null), &json!({ &site: "Leeds" })));

    let path = format!("/templates/{template}");
    ada.call("PATCH", &path, json!({ "name": "Visit", "details": { "type": "bug" } })).await;
    assert_eq!(ada.get(&path).await, json!({ "id": template, "name": "Visit", "details": { "type": "bug" } }));
    ada.call("DELETE", &path, json!(null)).await;
    assert_eq!(ada.get("/projects/WEB").await["templates"], json!([]));
}

#[tokio::test]
async fn repeating_work_is_created_when_it_is_due() {
    let server = Server::new();
    let ada = server.set_up().await;
    let project = ada.project("WEB").await;
    let me = ada.get("/me").await["id"].clone();
    let path = format!("/projects/{}/repeats", project["id"]);
    let patching = |start: NaiveDate| {
        json!({
            "details": { "type": "task", "title": "Patch servers", "assignee_id": me, "description": "- [ ] Restart" },
            "start_date": start.to_string(), "every": 1, "unit": "week", "due_after": 2, "is_for_sprint": true,
        })
    };

    // Nothing happens before the first day.
    let repeat = ada.call("POST", &path, patching(in_days(3))).await["id"].clone();
    create_due(&server.app, in_days(2));
    assert_eq!(items(&ada, &project).await.len(), 0);

    // On the day it is created once, dated, and its owner hears about it although they set it up.
    create_due(&server.app, in_days(3));
    create_due(&server.app, in_days(3));
    let found = items(&ada, &project).await;
    assert_eq!(found.len(), 1);
    assert_eq!(found[0]["start_date"], in_days(3).to_string());
    assert_eq!(found[0]["due_date"], in_days(5).to_string());
    let item = ada.get("/items/by-key/WEB-1").await;
    assert_eq!((&item["repeat"]["unit"], &item["description"]), (&json!("week"), &json!("- [ ] Restart")));
    assert_eq!(item["activity"][0]["user_name"], "Repeating work");
    let news = ada.get("/notifications").await;
    assert_eq!((&news[0]["kind"], &news[0]["made_by"]), (&json!("assigned"), &json!("Repeating work")));
    let listed = ada.get(&path).await[0].clone();
    assert_eq!((&listed["last_key"], &listed["next_date"]), (&json!("WEB-1"), &json!(in_days(10).to_string())));

    // After a long time switched off, only the latest is created. It goes into the running sprint.
    let team = project["teams"][0]["id"].clone();
    let sprint = json!({ "team_id": team, "name": "One", "start_date": in_days(0).to_string(), "end_date": in_days(14).to_string() });
    let sprint = add(&ada, &project, "sprints", sprint).await;
    ada.call("POST", &format!("/sprints/{sprint}/start"), json!(null)).await;
    create_due(&server.app, in_days(26));
    let found = items(&ada, &project).await;
    assert_eq!(found.len(), 2);
    assert_eq!((&found[1]["start_date"], &found[1]["sprint_id"]), (&json!(in_days(24).to_string()), &sprint));

    // Paused work waits, and deleting it leaves what it made.
    let mut paused = patching(in_days(3));
    paused["is_paused"] = json!(true);
    ada.call("PATCH", &format!("/repeats/{repeat}"), paused).await;
    create_due(&server.app, in_days(60));
    assert_eq!(items(&ada, &project).await.len(), 2);
    ada.call("DELETE", &format!("/repeats/{repeat}"), json!(null)).await;
    assert_eq!(ada.get("/items/by-key/WEB-1").await["repeat"], json!(null));
}

#[tokio::test]
async fn repeating_work_starts_today_and_can_be_changed() {
    let server = Server::new();
    let ada = server.set_up().await;
    let project = ada.project("WEB").await;
    ada.add_person("Vic", &project, "viewer").await;
    let path = format!("/projects/{}/repeats", project["id"]);
    let today = in_days(0);
    let body = |changes: Value| {
        let mut body = json!({ "details": { "title": "Check backups" }, "start_date": today.to_string(), "every": 1, "unit": "month" });
        body.as_object_mut().unwrap().extend(changes.as_object().unwrap().clone());
        body
    };
    for (changes, words) in [
        (json!({ "details": {} }), "title"),
        (json!({ "start_date": null }), "first day"),
        (json!({ "every": 0 }), "how often"),
        (json!({ "unit": "year" }), "days, weeks or months"),
        (json!({ "due_after": -1 }), "due up to"),
    ] {
        ada.refused("POST", &path, body(changes), WRONG, words).await;
    }
    server.sign_in("vic@example.com").await.refused("POST", &path, body(json!({})), StatusCode::FORBIDDEN, "").await;

    // Today's is created straight away, and not again when something about it changes.
    let repeat = ada.call("POST", &path, body(json!({}))).await["id"].clone();
    assert_eq!(items(&ada, &project).await.len(), 1);
    let daily = body(json!({ "details": { "title": "Check the backups" }, "unit": "day", "start_date": "2026-01-01" }));
    ada.call("PATCH", &format!("/repeats/{repeat}"), daily).await;
    assert_eq!(items(&ada, &project).await.len(), 1);
    assert_eq!(ada.get(&path).await[0]["next_date"], in_days(1).to_string());
    create_due(&server.app, in_days(1));
    assert_eq!(items(&ada, &project).await[1]["title"], "Check the backups");

    // Days before it was set up aren't caught up with.
    let weekly = body(json!({ "unit": "week", "start_date": (today - Days::new(8)).to_string() }));
    ada.call("POST", &path, weekly).await;
    assert_eq!(items(&ada, &project).await.len(), 2);
}

#[tokio::test]
async fn work_items_can_be_linked_in_several_ways() {
    let server = Server::new();
    let ada = server.set_up().await;
    let project = ada.project("WEB").await;
    let other = ada.project("HR").await;
    ada.add_person("Vic", &project, "viewer").await;
    let mut ids = Vec::new();
    for title in ["Login fails", "Can't sign in", "Certificate expired"] {
        ids.push(ada.item(&project, json!({ "title": title })).await["id"].clone());
    }
    let elsewhere = ada.item(&other, json!({ "title": "Hire" })).await["id"].clone();
    let path = |from: usize, kind: &str, to: usize| format!("/items/{}/links/{kind}/{}", ids[from], ids[to]);
    let nothing = json!(null);

    // Each link reads properly from both ends, whichever end it was made from.
    ada.call("PUT", &path(1, "duplicates", 0), nothing.clone()).await;
    ada.call("PUT", &path(2, "causes", 0), nothing.clone()).await;
    ada.call("PUT", &path(2, "relates_to", 1), nothing.clone()).await;
    ada.call("PUT", &path(1, "relates_to", 2), nothing.clone()).await;
    let links = async |number: u32| -> Vec<String> {
        let item = ada.get(&format!("/items/by-key/WEB-{number}")).await;
        let links = item["links"].as_array().unwrap().iter();
        links.map(|link| format!("{} {}", link["kind"].as_str().unwrap(), link["key"].as_str().unwrap())).collect()
    };
    assert_eq!(links(1).await, ["duplicated_by WEB-2", "caused_by WEB-3"]);
    assert_eq!(links(2).await, ["duplicates WEB-1", "relates_to WEB-3"]);
    assert_eq!(links(3).await, ["causes WEB-1", "relates_to WEB-2"]);
    let history = ada.get("/items/by-key/WEB-1").await["activity"].clone();
    assert_eq!(
        (&history[0]["field"], &history[0]["new_value"]),
        (&json!("caused_by"), &json!("WEB-3 Certificate expired"))
    );

    ada.refused("PUT", &path(0, "duplicates", 1), nothing.clone(), WRONG, "other way round").await;
    ada.refused("PUT", &path(0, "relates_to", 0), nothing.clone(), WRONG, "itself").await;
    ada.refused("PUT", &path(0, "likes", 1), nothing.clone(), StatusCode::NOT_FOUND, "kind of link").await;
    let far = format!("/items/{}/links/relates_to/{elsewhere}", ids[0]);
    ada.refused("PUT", &far, nothing.clone(), WRONG, "same project").await;
    let vic = server.sign_in("vic@example.com").await;
    vic.refused("DELETE", &path(1, "duplicates", 0), nothing.clone(), StatusCode::FORBIDDEN, "").await;

    // The bin hides links, and restoring brings them back. They can be removed from either end.
    ada.call("DELETE", &format!("/items/{}", ids[2]), nothing.clone()).await;
    assert_eq!(links(1).await, ["duplicated_by WEB-2"]);
    ada.call("POST", &format!("/bin/item/{}/restore", ids[2]), nothing.clone()).await;
    ada.call("DELETE", &path(0, "duplicated_by", 1), nothing.clone()).await;
    assert_eq!(links(1).await, ["caused_by WEB-3"]);
    assert_eq!(links(2).await, ["relates_to WEB-3"]);
}
