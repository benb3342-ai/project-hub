//! Tests for status reports: what they count, who can write them, and that they keep their figures.

mod common;

use axum::http::StatusCode;
use common::Server;
use rusqlite::Connection;
use serde_json::{Value, json};

#[tokio::test]
async fn a_report_keeps_the_figures_it_was_written_with() {
    let server = Server::new();
    let ada = server.set_up().await;
    let project = ada.project("WEB").await;
    let reports = format!("/projects/{}/status-reports", project["id"]);
    let state = |category: &str| {
        project["states"].as_array().unwrap().iter().find(|state| state["category"] == category).unwrap()["id"].clone()
    };
    let today = chrono::Utc::now().date_naive();
    let day = |offset: i64| (today + chrono::Duration::days(offset)).to_string();
    let milestone = json!({ "name": "Launch", "date": day(20) });
    let launch = ada.call("POST", &format!("/projects/{}/milestones", project["id"]), milestone).await["id"].clone();

    let add = async |title: &str, fields: Value| {
        let mut all = json!({ "title": title, "type": "task" });
        all.as_object_mut().unwrap().extend(fields.as_object().unwrap().clone());
        ada.item(&project, all).await["id"].clone()
    };
    let epic = add("Everything", json!({ "type": "epic", "milestone_id": launch })).await;
    let finished = add("Finished", json!({ "parent_id": epic, "state_id": state("done") })).await;
    let late = add("Late", json!({ "parent_id": epic, "due_date": day(-3) })).await;
    let waiting = add("Waiting", json!({ "start_date": day(0), "due_date": day(5) })).await;
    add("Dropped", json!({ "parent_id": epic, "state_id": state("cancelled"), "due_date": day(90) })).await;
    ada.call("PUT", &format!("/items/{waiting}/waits-for/{late}"), json!(null)).await;
    ada.call("POST", &format!("/projects/{}/baselines", project["id"]), json!({ "name": "Agreed" })).await;
    // Moved twice, so the report should show where it was before the first.
    for offset in [6, 30] {
        ada.call("PATCH", &format!("/items/{waiting}"), json!({ "due_date": day(offset) })).await;
    }
    // Finished too long ago to be news.
    let old = add("Old news", json!({ "state_id": state("done") })).await;
    let db = Connection::open(server.folder.0.join("data.db")).unwrap();
    db.execute(
        "UPDATE items SET state_since = '2020-01-01T00:00:00Z', created_at = '2020-01-01T00:00:00Z' WHERE id = ?",
        [old.as_i64()],
    )
    .unwrap();

    let words =
        json!({ "health": "at_risk", "summary": " Mostly fine ", "risks": "Parts", "period": 7, "day": day(0) });
    let id = ada.call("POST", &reports, words).await["id"].clone();
    let path = format!("/status-reports/{id}");
    let report = ada.get(&path).await;
    assert_eq!(report["summary"], "Mostly fine");
    let figures = &report["figures"];
    assert_eq!(figures["progress"], json!({ "total": 4, "done": 2, "in_progress": 0, "added": 3 }));
    let titles = |list: &str| -> Vec<String> {
        let items = figures[list]["items"].as_array().unwrap();
        assert_eq!(figures[list]["count"], items.len());
        items.iter().map(|item| item["title"].as_str().unwrap().to_owned()).collect()
    };
    assert_eq!(titles("finished"), ["Finished"]);
    assert_eq!(titles("overdue"), ["Late"]);
    assert_eq!(titles("held_up"), ["Waiting"]);
    assert!(titles("coming").is_empty());
    assert_eq!(titles("moved"), ["Waiting"]);
    assert_eq!(figures["moved"]["items"][0]["before"], day(5));
    assert_eq!(figures["moved"]["items"][0]["now"], day(30));
    assert_eq!(figures["milestones"][0]["total"], 2);
    assert_eq!(figures["milestones"][0]["done"], 1);
    assert_eq!(figures["plan"]["end"], day(30));
    assert_eq!(figures["plan"]["baseline"]["name"], "Agreed");

    ada.call("PATCH", &format!("/items/{late}"), json!({ "state_id": state("done") })).await;
    ada.call("DELETE", &format!("/items/{finished}"), json!(null)).await;
    ada.call("PATCH", &path, json!({ "health": "on_track", "summary": "Sorted" })).await;
    let after = ada.get(&path).await;
    assert_eq!(
        (&after["health"], &after["summary"], &after["risks"]),
        (&json!("on_track"), &json!("Sorted"), &json!(""))
    );
    assert_eq!(&after["figures"], figures);
}

#[tokio::test]
async fn members_write_reports_and_viewers_read_them() {
    let server = Server::new();
    let ada = server.set_up().await;
    let (project, other) = (ada.project("WEB").await, ada.project("OPS").await);
    for (name, role) in [("Bob", "member"), ("Cat", "member"), ("Vic", "viewer")] {
        ada.add_person(name, &project, role).await;
    }
    ada.add_person("Eve", &other, "member").await;
    let (bob, cat) = (server.sign_in("bob@example.com").await, server.sign_in("cat@example.com").await);
    let (vic, eve) = (server.sign_in("vic@example.com").await, server.sign_in("eve@example.com").await);
    let reports = format!("/projects/{}/status-reports", project["id"]);
    let new = json!({ "health": "on_track", "period": 14 });
    let wrong = StatusCode::UNPROCESSABLE_ENTITY;
    bob.refused("POST", &reports, json!({ "health": "great", "period": 7 }), wrong, "on track").await;
    bob.refused("POST", &reports, json!({ "health": "on_track", "period": 8 }), wrong, "7, 14 or 30").await;
    vic.refused("POST", &reports, new.clone(), StatusCode::FORBIDDEN, "member").await;
    let path = format!("/status-reports/{}", bob.call("POST", &reports, new.clone()).await["id"]);

    assert_eq!(vic.get(&reports).await[0]["created_by_name"], "Bob");
    vic.get(&path).await;
    for path in [&reports, &path] {
        assert_ne!(eve.try_call("GET", path, json!(null)).await.0, StatusCode::OK);
    }
    cat.refused("PATCH", &path, new, StatusCode::FORBIDDEN, "person who wrote").await;
    cat.refused("DELETE", &path, json!(null), StatusCode::FORBIDDEN, "person who wrote").await;
    bob.call("DELETE", &path, json!(null)).await;
    assert_eq!(ada.get(&reports).await, json!([]));
}
