//! Tests for the parts of an estimate beyond hours: other costs, contingency, margin and ranges.

mod common;

use axum::http::StatusCode;
use common::Server;
use serde_json::{Value, json};

const WRONG: StatusCode = StatusCode::UNPROCESSABLE_ENTITY;

#[tokio::test]
async fn costs_contingency_and_margin_add_up() {
    let server = Server::new();
    let ada = server.set_up().await;
    let project = ada.project("WEB").await;
    let skill = ada.call("POST", "/skills", json!({ "name": "Engineer", "hourly_rate": 5_000 })).await["id"].clone();
    let id =
        ada.call("POST", &format!("/projects/{}/estimates", project["id"]), json!({ "name": "Racks" })).await["id"]
            .clone();
    let path = format!("/estimates/{id}");
    let (lines, costs) = (format!("{path}/lines"), format!("{path}/costs"));
    let line = |best: Value, worst: Value| json!({ "phase": "Fit", "task": "Install", "quantity": 2, "hours_each": 5, "best_hours": best, "worst_hours": worst, "skill_id": skill });
    for (best, worst) in [(json!(6), json!(null)), (json!(null), json!(4))] {
        ada.refused("POST", &lines, line(best, worst), WRONG, "between the best and worst").await;
    }
    let first = ada.call("POST", &lines, line(json!(null), json!(null))).await["id"].clone();
    assert_eq!(ada.get(&path).await["range"], json!(null));
    ada.call("PATCH", &format!("/estimate-lines/{first}"), line(json!(4), json!(8))).await;

    let mileage = json!({ "kind": "travel", "phase": "Fit", "name": "Mileage", "quantity": 101, "unit": "miles", "unit_cost": 45 });
    let miles = ada.call("POST", &costs, mileage.clone()).await["id"].clone();
    ada.call("POST", &costs, json!({ "kind": "material", "name": "Firewall", "quantity": 1, "unit_cost": 45_455 }))
        .await;
    ada.refused("POST", &costs, json!({ "kind": "gift", "name": "x", "quantity": 1, "unit_cost": 1 }), WRONG, "kind")
        .await;
    ada.refused(
        "POST",
        &costs,
        json!({ "kind": "other", "name": "x", "quantity": 1, "unit_cost": -1 }),
        WRONG,
        "0 or more",
    )
    .await;
    ada.refused("PATCH", &path, json!({ "name": "Racks", "margin": 501 }), WRONG, "Contingency and margin").await;
    ada.call("PATCH", &path, json!({ "name": "Racks", "contingency": 10, "margin": 20 })).await;
    // Leaving them out keeps them.
    ada.call("PATCH", &path, json!({ "name": "Racks", "assumptions": "Power is on" })).await;

    // 10 hours at £50 is £500, and the rest is £45.45 and £454.55: £1,000, then £100, then 20% of £1,100.
    let found = ada.get(&path).await;
    let amounts =
        ["labour_cost", "other_cost", "contingency_cost", "margin_cost", "cost"].map(|name| found[name].clone());
    assert_eq!(amounts, [50_000, 50_000, 10_000, 22_000, 132_000].map(|amount| json!(amount)));
    let phase = |name: &str| {
        found["by_phase"].as_array().unwrap().iter().find(|phase| phase["name"] == name).unwrap()["cost"].clone()
    };
    assert_eq!((phase("Fit"), phase("No phase")), (json!(54_545), json!(45_455)));
    // 8 hours at best and 16 at worst, with the same things added.
    assert_eq!(
        found["range"],
        json!({ "best_hours": 8.0, "worst_hours": 16.0, "best_cost": 118_800, "worst_cost": 171_600 })
    );

    let (_, _, file) =
        server.request("GET", &format!("/api{path}/export").replace("/api", ""), &ada.cookie, vec![]).await;
    let file = String::from_utf8(file).unwrap();
    for row in
        ["Travel,Fit,Mileage,,,101,,,,,0.45,miles,45.45", "Contingency,,10%,,,,,,,,,,100", "Margin,,20%,,,,,,,,,,220"]
    {
        assert!(file.contains(row), "{row} in {file}");
    }

    ada.call("POST", &format!("{path}/approve"), json!(null)).await;
    for (method, path) in [("PATCH", format!("/estimate-costs/{miles}")), ("POST", costs)] {
        ada.refused(method, &path, mileage.clone(), StatusCode::CONFLICT, "approved").await;
    }
    ada.call("POST", &format!("{path}/reopen"), json!(null)).await;
    ada.call("DELETE", &format!("/estimate-costs/{miles}"), json!(null)).await;
    assert_eq!(ada.get(&path).await["other_cost"], 45_455);
}

#[tokio::test]
async fn costs_follow_the_estimates_rules() {
    let server = Server::new();
    let ada = server.set_up().await;
    let project = ada.project("WEB").await;
    let id =
        ada.call("POST", &format!("/projects/{}/estimates", project["id"]), json!({ "name": "Racks" })).await["id"]
            .clone();
    ada.add_person("Vic", &project, "viewer").await;
    let vic = server.sign_in("vic@example.com").await;
    let cost = json!({ "kind": "other", "name": "Skip hire", "quantity": 1, "unit": "½ week", "unit_cost": 9_900 });
    vic.refused("POST", &format!("/estimates/{id}/costs"), cost.clone(), StatusCode::FORBIDDEN, "member").await;
    let added = ada.call("POST", &format!("/estimates/{id}/costs"), cost).await["id"].clone();
    vic.refused("DELETE", &format!("/estimate-costs/{added}"), json!(null), StatusCode::FORBIDDEN, "member").await;
    // Any unit can be exported, and costs alone are enough to approve.
    ada.try_call("GET", &format!("/estimates/{id}/export"), json!(null)).await;
    ada.call("POST", &format!("/estimates/{id}/approve"), json!(null)).await;

    // The library keeps the range.
    let task = json!({ "task": "Fit rack", "hours_each": 4, "best_hours": 3, "worst_hours": 9 });
    ada.call("POST", "/library", task).await;
    assert_eq!(ada.get("/library").await[0]["worst_hours"], 9.0);
}
