//! Tests for keeping a plan on track: holidays, the critical path and baselines.

mod common;

use axum::http::StatusCode;
use common::Server;
use serde_json::{Value, json};

const WRONG: StatusCode = StatusCode::UNPROCESSABLE_ENTITY;

#[tokio::test]
async fn holidays_and_days_off_change_the_dates() {
    let server = Server::new();
    let ada = server.set_up().await;
    let project = ada.project("WEB").await;
    let bob = ada.add_person("Bob", &project, "member").await;
    let as_bob = server.sign_in("bob@example.com").await;
    let holiday = |start: &str, end: &str| json!({ "name": "Closed", "start_date": start, "end_date": end });
    let admins_only = "administrator";
    as_bob.refused("POST", "/holidays", holiday("2027-01-11", "2027-01-11"), StatusCode::FORBIDDEN, admins_only).await;
    ada.refused("POST", "/holidays", holiday("2027-01-11", "2027-01-10"), WRONG, "after the first").await;
    ada.refused("POST", "/holidays", holiday("2027-01-11", "2029-01-11"), WRONG, "after the first").await;
    ada.call("POST", "/holidays", json!({ "name": "Closed", "start_date": "2027-01-11" })).await;
    assert_eq!(ada.get("/projects/WEB").await["holidays"][0]["end_date"], "2027-01-11");

    // Bob is off on the Tuesday, and half of Wednesday.
    for (day, is_half) in [("2027-01-12", false), ("2027-01-13", true)] {
        let off = json!({ "user_id": bob, "start_date": day, "end_date": day, "is_half": is_half });
        ada.call("POST", &format!("/projects/{}/days-off", project["id"]), off).await;
    }
    let anyone = ada.item(&project, json!({ "title": "Anyone", "hours": 14.5 })).await;
    let bobs = ada.item(&project, json!({ "title": "Bob's", "hours": 14.5, "assignee_id": bob })).await;
    let request = json!({ "item_ids": [anyone["id"], bobs["id"]], "from": "2027-01-08" });
    ada.call("POST", &format!("/projects/{}/schedule", project["id"]), request).await;
    // Friday has 7 hours. Monday is the holiday, so the other 7.5 are on Tuesday, or spread over Bob's Wednesday and Thursday.
    assert_eq!(ada.get("/items/by-key/WEB-1").await["due_date"], "2027-01-12");
    assert_eq!(ada.get("/items/by-key/WEB-2").await["due_date"], "2027-01-14");

    let year = ada.get("/holidays").await.as_array().unwrap().len();
    let this_year = json!({ "year": chrono::Datelike::year(&chrono::Utc::now()) });
    as_bob.refused("POST", "/holidays/bank", this_year.clone(), StatusCode::FORBIDDEN, admins_only).await;
    assert_eq!(ada.call("POST", "/holidays/bank", this_year.clone()).await["added"], 8);
    assert_eq!(ada.call("POST", "/holidays/bank", this_year).await["added"], 0);
    ada.refused("POST", "/holidays/bank", json!({ "year": 9999 }), WRONG, "year").await;
    assert_eq!(ada.get("/holidays").await.as_array().unwrap().len(), year + 8);
}

#[tokio::test]
async fn the_critical_path_is_the_work_with_no_time_to_spare() {
    let server = Server::new();
    let ada = server.set_up().await;
    let project = ada.project("WEB").await;
    let timeline = format!("/projects/{}/timeline", project["id"]);
    assert_eq!(ada.get(&timeline).await["critical_path"], json!({ "end": null, "spare": {} }));

    let epic =
        ada.item(&project, json!({ "title": "All of it", "type": "epic", "due_date": "2027-03-01" })).await["id"]
            .clone();
    let add = async |title: &str, start: &str, due: &str| {
        let fields = json!({ "title": title, "start_date": start, "due_date": due, "parent_id": epic });
        ada.item(&project, fields).await["id"].clone()
    };
    // Design then build, over a weekend, with leaflets beside them that must be ready for the build.
    let design = add("Design", "2027-01-04", "2027-01-08").await;
    let leaflets = add("Leaflets", "2027-01-04", "2027-01-05").await;
    let build = add("Build", "2027-01-11", "2027-01-15").await;
    let extra = add("Extra", "2027-01-04", "2027-01-13").await;
    let finished = add("Finished", "2027-01-04", "2027-06-01").await;
    let done = project["states"].as_array().unwrap().iter().find(|state| state["category"] == "done").unwrap();
    ada.call("PATCH", &format!("/items/{finished}"), json!({ "state_id": done["id"] })).await;
    for first in [&design, &leaflets] {
        ada.call("PUT", &format!("/items/{build}/waits-for/{first}"), json!(null)).await;
    }
    let path = async || ada.get(&timeline).await["critical_path"].clone();
    let spare = |path: &Value, id: &Value| path["spare"][id.to_string()].clone();
    let found = path().await;
    assert_eq!(found["end"], "2027-01-15");
    assert_eq!([&design, &build, &leaflets, &extra].map(|id| spare(&found, id)), [0, 0, 3, 2]);
    // The epic only holds the rest, and finished work can't delay anything.
    assert_eq!((spare(&found, &epic), spare(&found, &finished)), (json!(null), json!(null)));

    // A design that runs two days into the build is late already.
    ada.call("PATCH", &format!("/items/{design}"), json!({ "due_date": "2027-01-12" })).await;
    assert_eq!(spare(&path().await, &design), -2);
}

#[tokio::test]
async fn baselines_remember_the_plan() {
    let server = Server::new();
    let ada = server.set_up().await;
    let project = ada.project("WEB").await;
    let baselines = format!("/projects/{}/baselines", project["id"]);
    ada.refused("POST", &baselines, json!({ "name": "Agreed" }), WRONG, "Nothing has dates").await;
    let add = async |title: &str, due: &str| {
        ada.item(&project, json!({ "title": title, "due_date": due })).await["id"].clone()
    };
    let moved = add("Moved", "2027-01-08").await;
    let deleted = add("Deleted", "2027-01-08").await;
    add("Left alone", "2027-01-12").await;
    let milestones = format!("/projects/{}/milestones", project["id"]);
    let launch = ada.call("POST", &milestones, json!({ "name": "Launch", "date": "2027-01-15" })).await["id"].clone();
    ada.add_person("Mel", &project, "member").await;
    ada.add_person("Vic", &project, "viewer").await;
    let (mel, vic) = (server.sign_in("mel@example.com").await, server.sign_in("vic@example.com").await);
    vic.refused("POST", &baselines, json!({ "name": "Mine" }), StatusCode::FORBIDDEN, "member").await;
    let id = ada.call("POST", &baselines, json!({ "name": "Agreed" })).await["id"].clone();
    let path = format!("/baselines/{id}");

    // Friday to the next Wednesday is three working days.
    ada.call("PATCH", &format!("/items/{moved}"), json!({ "due_date": "2027-01-13" })).await;
    ada.call("DELETE", &format!("/items/{deleted}"), json!(null)).await;
    ada.call("PATCH", &format!("/milestones/{launch}"), json!({ "name": "Launch", "date": "2027-01-14" })).await;
    add("New", "2027-01-20").await;
    let found = vic.get(&path).await;
    let slips: Vec<_> = found["items"].as_array().unwrap().iter().map(|item| (&item["title"], &item["slip"])).collect();
    assert_eq!(
        slips,
        [(&json!("Moved"), &json!(3)), (&json!("Deleted"), &json!(null)), (&json!("Left alone"), &json!(0))]
    );
    assert_eq!(found["items"][1]["item_id"], json!(null));
    assert_eq!((&found["milestones"][0]["slip"], &found["added"][0]["title"]), (&json!(-1), &json!("New")));
    assert_eq!(found["end"], json!({ "date": "2027-01-12", "date_now": "2027-01-20", "slip": 6 }));

    // What is gone for good is still in the baseline.
    ada.call("DELETE", &format!("/bin/item/{deleted}"), json!(null)).await;
    ada.call("DELETE", &format!("/milestones/{launch}"), json!(null)).await;
    let found = ada.get(&path).await;
    assert_eq!((&found["items"][1]["title"], &found["milestones"][0]["name"]), (&json!("Deleted"), &json!("Launch")));

    mel.refused("DELETE", &path, json!(null), StatusCode::FORBIDDEN, "admin").await;
    ada.call("DELETE", &path, json!(null)).await;
    assert_eq!(ada.get(&format!("/projects/{}/timeline", project["id"])).await["baselines"], json!([]));
}
