//! Tests for linking work to milestones, and for how busy people are.

mod common;

use axum::http::StatusCode;
use common::Server;
use serde_json::{Value, json};

#[tokio::test]
async fn work_can_be_linked_to_a_milestone() {
    let server = Server::new();
    let ada = server.set_up().await;
    let (project, other) = (ada.project("WEB").await, ada.project("OPS").await);
    let add = async |project: &Value, name: &str| {
        let body = json!({ "name": name, "date": "2027-03-01" });
        ada.call("POST", &format!("/projects/{}/milestones", project["id"]), body).await["id"].clone()
    };
    let (launch, theirs) = (add(&project, "Launch").await, add(&other, "Theirs").await);
    assert_eq!(ada.get("/projects/WEB").await["milestones"][0]["name"], "Launch");

    let item = ada.item(&project, json!({ "title": "Write the guide", "milestone_id": launch })).await;
    let path = format!("/items/{}", item["id"]);
    let wrong = StatusCode::UNPROCESSABLE_ENTITY;
    ada.refused("PATCH", &path, json!({ "milestone_id": theirs }), wrong, "milestone isn't available").await;
    ada.call("PATCH", &path, json!({ "milestone_id": null })).await;
    let changed = ada.call("PATCH", &path, json!({ "milestone_id": launch })).await;
    assert_eq!(changed["activity"][0]["new_value"], "Launch");

    // A copy is for the same milestone, but another project doesn't have it.
    let copy = ada.call("POST", &format!("{path}/copy"), json!({ "title": "Another guide" })).await;
    assert_eq!(copy["milestone_id"], launch);
    let moved =
        ada.call("POST", &format!("/items/{}/transfer", copy["id"]), json!({ "project_id": other["id"] })).await;
    assert!(moved["changes"].to_string().contains("leaves the milestone Launch"), "{moved}");
    assert_eq!(
        ada.get(&format!("/items/by-key/{}", moved["key"].as_str().unwrap())).await["milestone_id"],
        json!(null)
    );

    // Work outlives its milestone.
    ada.call("DELETE", &format!("/milestones/{launch}"), json!(null)).await;
    assert_eq!(ada.get("/items/by-key/WEB-1").await["milestone_id"], json!(null));
}

#[tokio::test]
async fn workload_adds_up_each_persons_weeks() {
    let server = Server::new();
    let ada = server.set_up().await;
    let (project, other) = (ada.project("WEB").await, ada.project("OPS").await);
    let bob = ada.add_person("Bob", &project, "member").await;
    ada.add_person("Vic", &project, "viewer").await;
    ada.call("PUT", &format!("/projects/{}/members/{bob}", other["id"]), json!({ "role": "member" })).await;
    // 6 January 2027 is a Wednesday, and Bob is off on the Thursday.
    let path = format!("/projects/{}/workload?from=2027-01-06", project["id"]);
    let off = json!({ "user_id": bob, "start_date": "2027-01-07", "end_date": "2027-01-07" });
    ada.call("POST", &format!("/projects/{}/days-off", project["id"]), off).await;

    let add = async |project: &Value, title: &str, more: Value| {
        let mut fields = json!({ "title": title, "type": "task", "assignee_id": bob });
        fields.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        ada.item(project, fields).await["id"].clone()
    };
    // Wednesday and Friday have 14.5 hours, and the next week has 37.
    let long = json!({ "hours": 53.5, "start_date": "2027-01-01", "due_date": "2027-01-15" });
    let long = add(&project, "Long", long).await;
    ada.call("POST", &format!("/items/{long}/time"), json!({ "day": "2027-01-05", "hours": 2 })).await;
    let undated = add(&project, "No dates", json!({ "hours": 5 })).await;
    add(&project, "An epic", json!({ "type": "epic", "hours": 500, "due_date": "2027-01-08" })).await;
    add(&other, "Secret work", json!({ "hours": 6, "due_date": "2027-01-12" })).await;

    let found = ada.get(&path).await;
    assert_eq!((found["weeks"][0].clone(), found["weeks"].as_array().unwrap().len()), (json!("2027-01-04"), 12));
    let people = found["people"].as_array().unwrap();
    assert_eq!(people.len(), 2, "viewers have no work");
    let bobs = people.iter().find(|person| person["user_id"] == bob).unwrap();
    assert_eq!((bobs["available"][0].clone(), bobs["available"][1].clone()), (json!(14.5), json!(37.0)));
    assert_eq!((bobs["elsewhere"][0].clone(), bobs["elsewhere"][1].clone()), (json!(0.0), json!(6.0)));
    assert_eq!(bobs["items"][0]["id"], long);
    let hours = |week: usize| bobs["items"][0]["weeks"][week].as_f64().unwrap();
    assert!((hours(0) - 14.5).abs() < 1e-9 && (hours(1) - 37.0).abs() < 1e-9, "{bobs}");
    assert_eq!(bobs["items"][1], json!({ "id": undated, "weeks": null }));
    assert!(!found.to_string().contains("Secret"));

    // Work without dates of its own uses its sprint's.
    let sprint = json!({ "name": "One", "start_date": "2027-01-18", "end_date": "2027-01-22" });
    let sprint = ada.call("POST", &format!("/projects/{}/sprints", project["id"]), sprint).await["id"].clone();
    ada.call("PATCH", &format!("/items/{undated}"), json!({ "sprint_id": sprint })).await;
    let found = ada.get(&path).await;
    let bobs = found["people"].as_array().unwrap().iter().find(|person| person["user_id"] == bob).unwrap();
    assert!((bobs["items"][1]["weeks"][2].as_f64().unwrap() - 5.0).abs() < 1e-9);

    let vic = server.sign_in("vic@example.com").await;
    vic.refused("GET", &path, json!(null), StatusCode::FORBIDDEN, "member").await;
}
