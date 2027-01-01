//! Tests for the weekly timesheet and time reports.

mod common;

use axum::http::StatusCode;
use common::Server;
use serde_json::{Value, json};

const WRONG: StatusCode = StatusCode::UNPROCESSABLE_ENTITY;

#[tokio::test]
async fn a_timesheet_holds_one_persons_week() {
    let server = Server::new();
    let ada = server.set_up().await;
    let (web, ops) = (ada.project("WEB").await, ada.project("OPS").await);
    let mo_id = ada.add_person("Mo", &web, "member").await;
    let mo = server.sign_in("mo@example.com").await;
    let category = |name: &str| {
        web["states"].as_array().unwrap().iter().find(|state| state["category"] == name).unwrap()["id"].clone()
    };
    let assigned = json!({ "title": "Mine", "assignee_id": mo_id, "state_id": category("in_progress") });
    let mine = ada.item(&web, assigned).await["id"].clone();
    let other = ada.item(&web, json!({ "title": "Other" })).await["id"].clone();
    let secret = ada.item(&ops, json!({ "title": "Secret" })).await["id"].clone();
    let titles = |sheet: &Value| -> Vec<String> {
        sheet["items"].as_array().unwrap().iter().map(|item| item["title"].as_str().unwrap().to_owned()).collect()
    };

    // 6 January 2027 is a Wednesday.
    let sheet = mo.get("/timesheet?day=2027-01-06").await;
    assert_eq!((&sheet["monday"], titles(&sheet)), (&json!("2027-01-04"), vec!["Mine".to_owned()]));
    for (day, hours) in [("2027-01-04", 2.5), ("2027-01-10", 1.0)] {
        mo.call("PUT", &format!("/items/{other}/time/{day}"), json!({ "hours": hours })).await;
    }
    // Ada's time doesn't show on Mo's.
    ada.call("PUT", &format!("/items/{other}/time/2027-01-04"), json!({ "hours": 8 })).await;
    let sheet = mo.get("/timesheet?day=2027-01-10").await;
    assert_eq!(titles(&sheet), ["Mine", "Other"]);
    assert_eq!(sheet["items"][1]["days"].as_array().unwrap().len(), 2);
    assert_eq!(sheet["items"][1]["days"][0]["hours"], 2.5);
    // The week after offers it again, and the one after that doesn't.
    assert_eq!(titles(&mo.get("/timesheet?day=2027-01-11").await).len(), 2);
    assert_eq!(titles(&mo.get("/timesheet?day=2027-01-18").await), ["Mine"]);

    // Time in several parts: more goes on the latest, and less comes off the latest first.
    for (hours, note) in [(1, "Morning"), (2, "Afternoon")] {
        let entry = json!({ "day": "2027-01-05", "hours": hours, "note": note });
        mo.call("POST", &format!("/items/{mine}/time"), entry).await;
    }
    let tuesday = format!("/items/{mine}/time/2027-01-05");
    for (total, parts) in [(4.0, vec![1.0, 3.0]), (0.5, vec![0.5]), (0.0, vec![])] {
        mo.call("PUT", &tuesday, json!({ "hours": total })).await;
        let item = mo.get("/items/by-key/WEB-1").await;
        let mut found: Vec<f64> =
            item["time"].as_array().unwrap().iter().map(|entry| entry["hours"].as_f64().unwrap()).collect();
        found.sort_by(f64::total_cmp);
        assert_eq!(found, parts, "{total} hours");
    }
    for hours in [-1, 25] {
        mo.refused("PUT", &tuesday, json!({ "hours": hours }), WRONG, "0 to 24").await;
    }
    let path = format!("/items/{secret}/time/2027-01-05");
    mo.refused("PUT", &path, json!({ "hours": 1 }), StatusCode::NOT_FOUND, "project").await;

    // A viewer sees what they recorded before, but can't change it or add more.
    ada.call("PUT", &format!("/projects/{}/members/{mo_id}", web["id"]), json!({ "role": "viewer" })).await;
    let sheet = mo.get("/timesheet?day=2027-01-06").await;
    assert_eq!((titles(&sheet), &sheet["items"][0]["is_open"]), (vec!["Other".to_owned()], &json!(false)));
    mo.refused("PUT", &tuesday, json!({ "hours": 1 }), StatusCode::FORBIDDEN, "member").await;
}

#[tokio::test]
async fn reports_add_up_time_people_can_see() {
    let server = Server::new();
    let ada = server.set_up().await;
    let (web, ops) = (ada.project("WEB").await, ada.project("OPS").await);
    let mo_id = ada.add_person("Mo", &web, "viewer").await;
    let mo = server.sign_in("mo@example.com").await;
    let skill = ada.call("POST", "/skills", json!({ "name": "Cabling" })).await["id"].clone();
    let cable = ada.item(&web, json!({ "title": "=Cable", "skill_id": skill })).await["id"].clone();
    let plan = ada.item(&web, json!({ "title": "Plan" })).await["id"].clone();
    let patch = ada.item(&ops, json!({ "title": "Patch" })).await["id"].clone();
    // The Sunday and the Monday are in different weeks.
    for (item, day, hours) in [
        (&cable, "2027-01-10", 2.0),
        (&cable, "2027-01-11", 3.0),
        (&plan, "2027-01-11", 1.0),
        (&patch, "2027-02-01", 4.0),
    ] {
        ada.call("PUT", &format!("/items/{item}/time/{day}"), json!({ "hours": hours })).await;
    }
    let ask = "/time-report?from=2027-01-01&to=2027-02-28";
    let report = ada.get(&format!("{ask}&rows=skill&columns=week")).await;
    assert_eq!(report["columns"], json!(["2027-01-04", "2027-01-11", "2027-02-01"]));
    assert_eq!(
        report["rows"],
        json!([
            { "key": "0cabling", "name": "Cabling", "hours": 5.0, "cells": [2.0, 3.0, null] },
            { "key": report["rows"][1]["key"], "name": "No skill set", "hours": 5.0, "cells": [null, 1.0, 4.0] },
        ])
    );
    let hours = async |question: &str| -> f64 {
        let report = ada.get(&format!("{ask}{question}")).await;
        report["rows"].as_array().unwrap().iter().map(|row| row["hours"].as_f64().unwrap()).sum()
    };
    assert_eq!(hours("").await, 10.0);
    assert_eq!(hours(&format!("&project_id={}", ops["id"])).await, 4.0);
    assert_eq!(hours(&format!("&user_id={mo_id}&rows=item")).await, 0.0);

    // Mo isn't in the other project, so its time doesn't show.
    let report = mo.get(&format!("{ask}&rows=project&columns=month")).await;
    assert_eq!((&report["columns"], report["rows"].as_array().unwrap().len()), (&json!(["2027-01"]), 1));
    assert_eq!(mo.get("/time-report/people").await.as_array().unwrap().len(), 1);

    for (question, words) in [
        ("from=2027-02-01&to=2027-01-01", "before"),
        ("from=&to=2027-01-01", "first and last"),
        ("from=2027-01-01&to=2027-01-02&rows=users.password_hash", "add the hours up by"),
    ] {
        ada.refused("GET", &format!("/time-report?{question}"), json!(null), WRONG, words).await;
    }

    let file = async |path: &str| {
        let (status, _, file) = server.request("GET", path, &ada.cookie, vec![]).await;
        assert_eq!(status, StatusCode::OK);
        String::from_utf8(file).unwrap()
    };
    let table = file("/time-report/export?from=2027-01-01&to=2027-02-28&rows=project&columns=month").await;
    assert!(table.contains("Project,2027-01,2027-02,Total hours\r\nOPS,,4,4\r\nWEB,6,,6"), "{table}");
    let entries = file("/time-report/entries/export?from=2027-01-01&to=2027-01-31").await;
    assert_eq!(entries.lines().count(), 4, "{entries}");
    // Excel would run a title that starts with an equals sign.
    assert!(!entries.contains(",=Cable"), "{entries}");
}
