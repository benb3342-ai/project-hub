//! Tests for saved versions of estimates, and for budget against actual.

mod common;

use axum::http::StatusCode;
use common::{Person, Server};
use rusqlite::Connection;
use serde_json::{Value, json};

const WRONG: StatusCode = StatusCode::UNPROCESSABLE_ENTITY;

/// An estimate with two tasks at £50 an hour (10 and 4 hours), £100 of cable, 10% contingency and 20% margin.
async fn estimate(ada: &Person<'_>, project: &Value) -> String {
    let skill = ada.call("POST", "/skills", json!({ "name": "Engineer", "hourly_rate": 5_000 })).await["id"].clone();
    let path = format!("/projects/{}/estimates", project["id"]);
    let id = ada.call("POST", &path, json!({ "name": "Racks" })).await["id"].clone();
    let path = format!("/estimates/{id}");
    for (task, hours) in [("Install", 10), ("Test", 4)] {
        let line = json!({ "phase": "Fit", "task": task, "quantity": 1, "hours_each": hours, "skill_id": skill });
        ada.call("POST", &format!("{path}/lines"), line).await;
    }
    let cable = json!({ "kind": "material", "name": "Cable", "quantity": 1, "unit_cost": 10_000 });
    ada.call("POST", &format!("{path}/costs"), cable).await;
    ada.call("PATCH", &path, json!({ "name": "Racks", "contingency": 10, "margin": 20 })).await;
    path
}

#[tokio::test]
async fn versions_keep_an_estimate_as_it_was() {
    let server = Server::new();
    let ada = server.set_up().await;
    let project = ada.project("WEB").await;
    let path = estimate(&ada, &project).await;
    ada.add_person("Mo", &project, "member").await;
    ada.add_person("Vic", &project, "viewer").await;
    let (mo, vic) = (server.sign_in("mo@example.com").await, server.sign_in("vic@example.com").await);
    let versions = format!("{path}/versions");

    mo.call("POST", &versions, json!({ "name": "First draft" })).await;
    mo.refused("POST", &versions, json!({ "name": "x".repeat(101) }), WRONG, "100").await;
    let line = ada.get(&path).await["lines"][0]["id"].clone();
    let longer = json!({ "phase": "Fit", "task": "Install", "quantity": 1, "hours_each": 20, "skill_id": null });
    ada.call("PATCH", &format!("/estimate-lines/{line}"), longer).await;
    ada.call("POST", &format!("{path}/approve"), json!(null)).await;
    // Approving has already kept it, so reopening doesn't keep it twice.
    ada.call("POST", &format!("{path}/reopen"), json!(null)).await;

    let found = ada.get(&versions).await;
    assert_eq!(found.as_array().unwrap().len(), 2);
    assert_eq!((&found[0]["number"], &found[0]["is_approved"]), (&json!(2), &json!(true)));
    assert_eq!((&found[1]["name"], &found[1]["hours"]), (&json!("First draft"), &json!(14.0)));
    // £800, then 10%, then 20%.
    assert_eq!(found[1]["cost"], 105_600);
    let first = ada.get(&format!("/estimate-versions/{}", found[1]["id"])).await;
    assert_eq!((&first["lines"][0]["id"], &first["lines"][0]["hours"]), (&line, &json!(10.0)));
    assert_eq!(first["lines"][0].get("hours_spent"), None);

    // Versions show rates, so viewers can't see them.
    for path in [versions.clone(), format!("/estimate-versions/{}", found[1]["id"])] {
        vic.refused("GET", &path, json!(null), StatusCode::FORBIDDEN, "member").await;
    }
    let approved = format!("/estimate-versions/{}", found[0]["id"]);
    mo.refused("DELETE", &approved, json!(null), StatusCode::FORBIDDEN, "approved").await;
    mo.call("DELETE", &format!("/estimate-versions/{}", found[1]["id"]), json!(null)).await;
    ada.call("POST", &versions, json!({})).await;
    let found = ada.get(&versions).await;
    assert_eq!(found[0]["number"], 3);
    mo.refused(
        "DELETE",
        &format!("/estimate-versions/{}", found[0]["id"]),
        json!(null),
        StatusCode::FORBIDDEN,
        "saved",
    )
    .await;
}

#[tokio::test]
async fn a_budget_adds_up_what_work_cost() {
    let server = Server::new();
    let ada = server.set_up().await;
    let project = ada.project("WEB").await;
    let path = estimate(&ada, &project).await;
    ada.add_person("Mo", &project, "member").await;
    let mo = server.sign_in("mo@example.com").await;
    ada.call("POST", &format!("{path}/approve"), json!(null)).await;
    ada.call("POST", &format!("{path}/create-items"), json!(null)).await;
    let budget = format!("{path}/budget");

    // £800 and 10%. The margin is left out.
    let totals = ada.get(&budget).await["totals"].clone();
    assert_eq!(
        ["budget", "spent_cost", "forecast_cost"].map(|name| totals[name].as_i64().unwrap()),
        [88_000, 0, 80_000]
    );

    let found = ada.get(&path).await;
    let (install, test) = (&found["lines"][0], &found["lines"][1]);
    let record = async |item: &Value, hours: f64| {
        mo.call("POST", &format!("/items/{item}/time"), json!({ "day": "2027-01-04", "hours": hours })).await;
    };
    // Twelve hours on a task of ten, and a finished task that took one hour of four.
    record(&install["item_id"], 12.0).await;
    record(&test["item_id"], 1.0).await;
    let done = project["states"].as_array().unwrap().iter().find(|state| state["category"] == "done").unwrap();
    ada.call("PATCH", &format!("/items/{}", test["item_id"]), json!({ "state_id": done["id"] })).await;
    // Work that was added to the epic later, without a skill, so without a price.
    let epic = ada.get(&format!("/items/by-key/{}", install["item_key"].as_str().unwrap())).await["parent_id"].clone();
    let extra = ada.item(&project, json!({ "title": "Tidy up", "type": "task", "parent_id": epic, "hours": 3 })).await;
    record(&extra["id"], 2.0).await;
    let found = ada.get(&budget).await;
    let forecasts: Vec<_> = found["lines"].as_array().unwrap().iter().map(|line| &line["forecast_cost"]).collect();
    assert_eq!(forecasts, [&json!(60_000), &json!(5_000)]);
    assert_eq!(found["extra_work"][0]["task"], "Tidy up");
    assert_eq!(found["totals"]["unpriced_hours"], 2.0);
    assert_eq!(found["totals"]["hours_spent"], 15.0);
    assert_eq!(found["totals"]["forecast_hours"], 16.0);

    // Someone says the first task needs fifteen hours in all.
    let expected = format!("/estimate-lines/{}/expected", install["id"]);
    mo.call("PUT", &expected, json!({ "hours": 15 })).await;
    mo.refused("PUT", &expected, json!({ "hours": -1 }), WRONG, "0 or more").await;

    // Half the cable is paid for, and a skip that nobody planned, less a refund.
    let cable = found["costs"][0]["id"].clone();
    let pay = async |cost: Value, amount: i64| {
        let payment = json!({ "cost_id": cost, "day": "2027-01-05", "name": "Invoice", "amount": amount });
        mo.call("POST", &format!("{path}/spending"), payment).await["id"].clone()
    };
    pay(cable.clone(), 5_000).await;
    let skip = pay(json!(null), 20_000).await;
    pay(json!(null), -1_000).await;
    let totals = ada.get(&budget).await["totals"].clone();
    // £600, £50, £50 and £190 so far. £750, £50, £100 and £190 in the end.
    assert_eq!((&totals["spent_cost"], &totals["forecast_cost"]), (&json!(89_000), &json!(109_000)));
    mo.call("PUT", &format!("/estimate-costs/{cable}/settled"), json!({ "is_settled": true })).await;
    assert_eq!(ada.get(&budget).await["totals"]["forecast_cost"], 104_000);

    for (payment, words) in [
        (json!({ "day": "2027-01-05", "name": "x", "amount": 0 }), "amount"),
        (json!({ "day": null, "name": "x", "amount": 1 }), "day"),
    ] {
        mo.refused("POST", &format!("{path}/spending"), payment, WRONG, words).await;
    }
    let elsewhere = json!({ "cost_id": 999, "day": "2027-01-05", "name": "x", "amount": 1 });
    mo.refused("POST", &format!("{path}/spending"), elsewhere, StatusCode::NOT_FOUND, "cost").await;
    ada.add_person("Jo", &project, "member").await;
    let jo = server.sign_in("jo@example.com").await;
    jo.refused("DELETE", &format!("/spending/{skip}"), json!(null), StatusCode::FORBIDDEN, "recorded").await;
    ada.call("DELETE", &format!("/spending/{skip}"), json!(null)).await;
}

#[tokio::test]
async fn tasks_added_later_join_the_same_epic() {
    let server = Server::new();
    let ada = server.set_up().await;
    let project = ada.project("WEB").await;
    let path = estimate(&ada, &project).await;
    let approve = async || {
        ada.call("POST", &format!("{path}/approve"), json!(null)).await;
        ada.call("POST", &format!("{path}/create-items"), json!(null)).await;
    };
    approve().await;
    // Data from before 1.18.0 doesn't say which epic it was, or keep versions. Both are worked out.
    {
        let db = Connection::open(server.folder.0.join("data.db")).unwrap();
        db.execute_batch("UPDATE estimates SET epic_id = NULL; DELETE FROM estimate_versions").unwrap();
        let upgrade = include_str!("../src/schema/21-versions-and-budgets.sql");
        db.execute_batch(&upgrade[upgrade.find("UPDATE estimates").unwrap()..]).unwrap();
    }
    ada.call("POST", &format!("{path}/reopen"), json!(null)).await;
    assert_eq!(ada.get(&format!("{path}/versions")).await[0]["is_approved"], true);
    let line = json!({ "phase": "Fit", "task": "Label", "quantity": 1, "hours_each": 1 });
    ada.call("POST", &format!("{path}/lines"), line).await;
    approve().await;
    let items = ada.get(&format!("/projects/{}/items", project["id"])).await;
    let count = |kind: &str| items.as_array().unwrap().iter().filter(|item| item["type"] == kind).count();
    assert_eq!((count("epic"), count("feature"), count("task")), (1, 1, 3));
}
