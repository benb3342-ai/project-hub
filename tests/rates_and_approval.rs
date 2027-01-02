//! Tests for rates that change, overtime, timers, approving time and earned value.

mod common;

use axum::http::StatusCode;
use chrono::{Days, Utc};
use common::{BACK_TO_16, Folder, Server};
use rusqlite::Connection;
use serde_json::{Value, json};

const WRONG: StatusCode = StatusCode::UNPROCESSABLE_ENTITY;

fn day(offset: i64) -> String {
    let today = Utc::now().date_naive();
    let days = Days::new(offset.unsigned_abs());
    if offset < 0 { today - days } else { today + days }.to_string()
}

fn category(project: &Value, name: &str) -> Value {
    project["states"].as_array().unwrap().iter().find(|state| state["category"] == name).unwrap()["id"].clone()
}

#[tokio::test]
async fn rates_change_from_a_day() {
    let server = Server::new();
    let ada = server.set_up().await;
    let project = ada.project("WEB").await;
    ada.add_person("Mo", &project, "member").await;
    let mo = server.sign_in("mo@example.com").await;
    let new = json!({ "name": "Engineer", "hourly_rate": 5_000, "overtime_rate": 8_000 });
    let skill = ada.call("POST", "/skills", new).await["id"].clone();
    let (soon, later) = (day(1), day(40));
    let rates = format!("/skills/{skill}/rates");
    ada.call("PUT", &format!("{rates}/{later}"), json!({ "hourly_rate": 6_000 })).await;
    ada.refused("PUT", &format!("{rates}/soon"), json!({ "hourly_rate": 1 }), WRONG, "day").await;
    ada.refused("PUT", &format!("{rates}/{later}"), json!({ "hourly_rate": -1 }), WRONG, "0 or more").await;
    mo.refused("PUT", &format!("{rates}/{later}"), json!({}), StatusCode::FORBIDDEN, "administrator").await;
    let found = ada.get("/skills").await;
    assert_eq!((&found[0]["hourly_rate"], found[0]["rates"].as_array().unwrap().len()), (&json!(5_000), 2));
    assert!(!mo.get("/skills").await.to_string().contains("rate"));

    // An estimate uses today's rates, or the ones on a day it names.
    let path = format!("/projects/{}/estimates", project["id"]);
    let id = ada.call("POST", &path, json!({ "name": "Racks" })).await["id"].clone();
    let path = format!("/estimates/{id}");
    for kind in [json!(null), json!("overtime")] {
        let line = json!({ "task": "Install", "quantity": 1, "hours_each": 10, "skill_id": skill, "rate_type": kind });
        ada.call("POST", &format!("{path}/lines"), line).await;
    }
    let costs = |estimate: &Value| [0, 1].map(|line| estimate["lines"][line]["cost"].as_i64().unwrap());
    let estimate = ada.get(&path).await;
    assert_eq!(costs(&estimate), [50_000, 80_000]);
    assert_eq!(estimate["lines"][1]["rate_type"], "overtime");
    ada.call("PATCH", &path, json!({ "name": "Racks", "rates_on": later })).await;
    assert_eq!(costs(&ada.get(&path).await), [50_000, 80_000]);
    ada.call("POST", &format!("{path}/refresh-rates"), json!(null)).await;
    // The later rates have none for overtime, so it costs the same as any other hour.
    assert_eq!(costs(&ada.get(&path).await), [60_000, 60_000]);
    ada.call("PATCH", &path, json!({ "name": "Racks" })).await;
    assert_eq!(ada.get(&path).await["rates_on"], json!(later));
    ada.call("PATCH", &path, json!({ "name": "Racks", "rates_on": null })).await;
    ada.call("POST", &format!("{path}/refresh-rates"), json!(null)).await;

    // Recorded time costs what the estimate agreed until the skill's rate changes.
    ada.call("POST", &format!("{path}/approve"), json!(null)).await;
    ada.call("POST", &format!("{path}/create-items"), json!(null)).await;
    let item = ada.get(&path).await["lines"][0]["item_id"].clone();
    let record = |day: String, hours: i64, is_overtime: bool| {
        let (ada, item) = (&ada, item.clone());
        async move {
            let entry = json!({ "day": day, "hours": hours, "is_overtime": is_overtime });
            ada.call("POST", &format!("/items/{item}/time"), entry).await;
        }
    };
    record(day(0), 2, false).await;
    record(day(0), 1, true).await;
    record(later.clone(), 3, false).await;
    let budget = ada.get(&format!("{path}/budget")).await;
    // 2 hours at £50, 1 at £80 and 3 at £60, then 4 more at today's £50.
    assert_eq!(budget["lines"][0]["spent_cost"], 36_000);
    assert_eq!(budget["lines"][0]["forecast_cost"], 56_000);
    ada.call("DELETE", &format!("{rates}/{later}"), json!(null)).await;
    assert_eq!(ada.get(&format!("{path}/budget")).await["lines"][0]["spent_cost"], 33_000);

    // Correcting a skill changes the rates it has today, not the ones to come.
    ada.call("PUT", &format!("{rates}/{soon}"), json!({ "hourly_rate": 7_000 })).await;
    ada.call("PATCH", &format!("/skills/{skill}"), json!({ "name": "Engineer", "hourly_rate": 5_500 })).await;
    let found = ada.get("/skills").await;
    assert_eq!(
        (&found[0]["rates"][0]["hourly_rate"], &found[0]["rates"][1]["hourly_rate"]),
        (&json!(5_500), &json!(7_000))
    );
    let report = mo.get(&format!("/time-report?from={}&to={later}&rows=kind", day(0))).await;
    assert_eq!((&report["rows"][1]["name"], &report["rows"][1]["hours"]), (&json!("Overtime"), &json!(1.0)));
}

#[tokio::test]
async fn a_timer_records_time_when_it_stops() {
    let server = Server::new();
    let ada = server.set_up().await;
    let project = ada.project("WEB").await;
    ada.add_person("Vic", &project, "viewer").await;
    let vic = server.sign_in("vic@example.com").await;
    let (one, two) =
        (ada.item(&project, json!({ "title": "One" })).await, ada.item(&project, json!({ "title": "Two" })).await);
    let start = |item: &Value| format!("/items/{}/timer", item["id"]);
    let today = json!({ "day": day(0) });

    assert_eq!(ada.get("/timer").await, json!(null));
    vic.refused("PUT", &start(&one), today.clone(), StatusCode::FORBIDDEN, "member").await;
    ada.call("PUT", &start(&one), today.clone()).await;
    ada.refused("PUT", &start(&one), today.clone(), StatusCode::CONFLICT, "already").await;
    assert_eq!(ada.get("/timer").await["key"], "WEB-1");
    assert_eq!(vic.get("/timer").await, json!(null));

    // Starting another records the first.
    let back = |time: &str| {
        let sql = format!("UPDATE timers SET started_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now', '{time}')");
        server.app.db().execute(&sql, []).unwrap();
    };
    back("-90 minutes");
    ada.call("PUT", &start(&two), today.clone()).await;
    assert_eq!(ada.get("/items/by-key/WEB-1").await["hours_spent"], 1.5);
    // One that ran all weekend has to be corrected first.
    back("-50 hours");
    ada.refused("PUT", &start(&one), today.clone(), StatusCode::CONFLICT, "Stop the timer").await;
    let entry = json!({ "day": day(0), "hours": 2, "note": "Racks", "is_overtime": true });
    ada.call("POST", "/timer/stop", entry.clone()).await;
    let time = ada.get("/items/by-key/WEB-2").await["time"][0].clone();
    assert_eq!((&time["hours"], &time["note"], &time["is_overtime"]), (&json!(2.0), &json!("Racks"), &json!(true)));
    ada.refused("POST", "/timer/stop", entry, StatusCode::NOT_FOUND, "timer").await;
    ada.call("PUT", &start(&one), today).await;
    ada.call("DELETE", "/timer", json!(null)).await;
    assert_eq!(ada.get("/items/by-key/WEB-1").await["hours_spent"], 1.5);
}

#[tokio::test]
async fn a_manager_approves_each_week() {
    let server = Server::new();
    let ada = server.set_up().await;
    let (web, ops) = (ada.project("WEB").await, ada.project("OPS").await);
    let mo_id = ada.add_person("Mo", &web, "member").await;
    let grace_id = ada.add_person("Grace", &web, "viewer").await;
    ada.call("PUT", &format!("/projects/{}/members/{mo_id}", ops["id"]), json!({ "role": "member" })).await;
    let (mo, grace) = (server.sign_in("mo@example.com").await, server.sign_in("grace@example.com").await);
    let (seen, hidden) =
        (ada.item(&web, json!({ "title": "Seen" })).await, ada.item(&ops, json!({ "title": "Hidden" })).await);
    let on = |item: &Value, day: &str| format!("/items/{}/time/{day}", item["id"]);
    mo.call("PUT", &on(&seen, "2027-01-05"), json!({ "hours": 5 })).await;
    mo.call("PUT", &on(&hidden, "2027-01-06"), json!({ "hours": 2 })).await;

    // Nobody has to approve anything until an administrator says who does.
    let send = "/timesheet/2027-01-06/send";
    mo.refused("PUT", send, json!(null), StatusCode::CONFLICT, "Nobody").await;
    let person = format!("/users/{mo_id}");
    ada.refused("PATCH", &person, json!({ "approver_id": mo_id }), WRONG, "someone else").await;
    ada.call("PATCH", &person, json!({ "approver_id": grace_id })).await;
    assert_eq!(mo.get("/timesheet?day=2027-01-04").await["approval"]["approver_name"], "Grace");
    mo.call("PUT", send, json!(null)).await;
    assert_eq!(grace.get("/sent-weeks/count").await["waiting"], 1);
    assert_eq!(ada.get("/sent-weeks/count").await["waiting"], 0);

    assert_eq!(grace.get("/sent-weeks").await[0]["hours"], 7.0);
    assert_eq!(ada.get("/sent-weeks").await[0]["is_mine"], false);
    assert_eq!(mo.get("/sent-weeks").await, json!([]));

    // While it waits, none of its time can change, and the other weeks' can.
    let conflict = StatusCode::CONFLICT;
    mo.refused("PUT", &on(&seen, "2027-01-10"), json!({ "hours": 1 }), conflict, "waiting").await;
    let entry = json!({ "day": "2027-01-04", "hours": 1 });
    mo.refused("POST", &format!("/items/{}/time", seen["id"]), entry, conflict, "waiting").await;
    let time = ada.get("/items/by-key/WEB-1").await["time"][0]["id"].clone();
    ada.refused("DELETE", &format!("/time/{time}"), json!(null), conflict, "waiting").await;
    mo.call("PUT", &on(&seen, "2027-01-11"), json!({ "hours": 1 })).await;

    // The approver sees all the hours, but not the titles of work they can't open.
    let week = format!("/sent-weeks/{mo_id}/2027-01-04");
    let found = grace.get(&week).await;
    assert_eq!((&found["entries"][0]["title"], &found["entries"][1]["title"]), (&json!("Seen"), &json!(null)));
    assert_eq!(found["entries"][1]["hours"], 2.0);
    mo.refused("GET", &week, json!(null), StatusCode::FORBIDDEN, "approves").await;
    mo.refused("POST", &week, json!({ "is_approved": true }), StatusCode::FORBIDDEN, "approves").await;

    grace.refused("POST", &week, json!({ "is_approved": false }), WRONG, "reason").await;
    grace.call("POST", &week, json!({ "is_approved": false, "reason": "Wednesday is missing" })).await;
    assert_eq!(mo.get("/timesheet?day=2027-01-04").await["approval"]["reason"], "Wednesday is missing");
    mo.call("PUT", &on(&seen, "2027-01-06"), json!({ "hours": 3 })).await;
    mo.call("PUT", send, json!(null)).await;
    mo.call("DELETE", send, json!(null)).await;
    mo.call("PUT", send, json!(null)).await;
    // An administrator can step in.
    ada.call("POST", &week, json!({ "is_approved": true })).await;
    mo.refused("PUT", &on(&seen, "2027-01-06"), json!({ "hours": 1 }), conflict, "approved").await;
    mo.refused("DELETE", send, json!(null), conflict, "isn't waiting").await;
    let report = "/time-report?from=2027-01-01&to=2027-01-31&rows=person";
    assert_eq!(ada.get(report).await["rows"][0]["hours"], 11.0);
    assert_eq!(ada.get(&format!("{report}&is_approved=true")).await["rows"][0]["hours"], 10.0);
}

#[tokio::test]
async fn earned_value_compares_the_plan_with_what_happened() {
    let server = Server::new();
    let ada = server.set_up().await;
    let project = ada.project("WEB").await;
    let every_day = json!({ "working_hours": [8, 8, 8, 8, 8, 8, 8] });
    ada.call("PATCH", &format!("/projects/{}", project["id"]), every_day).await;
    let skill = ada.call("POST", "/skills", json!({ "name": "Engineer", "hourly_rate": 5_000 })).await["id"].clone();
    let path = format!("/projects/{}/estimates", project["id"]);
    let id = ada.call("POST", &path, json!({ "name": "Racks" })).await["id"].clone();
    let path = format!("/estimates/{id}");
    for task in ["Install", "Test", "Write up"] {
        let line = json!({ "task": task, "quantity": 1, "hours_each": 10, "skill_id": skill });
        ada.call("POST", &format!("{path}/lines"), line).await;
    }
    let cable = json!({ "kind": "material", "name": "Cable", "quantity": 1, "unit_cost": 20_000 });
    ada.call("POST", &format!("{path}/costs"), cable).await;
    ada.call("POST", &format!("{path}/approve"), json!(null)).await;
    ada.call("POST", &format!("{path}/create-items"), json!(null)).await;
    let items: Vec<Value> =
        ada.get(&path).await["lines"].as_array().unwrap().iter().map(|line| line["item_id"].clone()).collect();
    // The first should be finished, the second half done, and the third has no dates.
    let dates = |start: i64, due: i64| json!({ "start_date": day(start), "due_date": day(due) });
    ada.call("PATCH", &format!("/items/{}", items[0]), dates(-5, -2)).await;
    ada.call("PATCH", &format!("/items/{}", items[1]), dates(-1, 2)).await;
    ada.call("POST", &format!("/projects/{}/baselines", project["id"]), json!({ "name": "Agreed" })).await;
    ada.call("PATCH", &format!("/items/{}", items[1]), dates(1, 2)).await;
    ada.call("PATCH", &format!("/items/{}", items[0]), json!({ "state_id": category(&project, "done") })).await;
    for (item, hours) in [(0, 12), (1, 4)] {
        ada.call("POST", &format!("/items/{}/time", items[item]), json!({ "day": day(0), "hours": hours })).await;
    }
    let cost = ada.get(&path).await["costs"][0]["id"].clone();
    let paid = json!({ "cost_id": cost, "name": "Invoice", "day": day(0), "amount": 5_000 });
    ada.call("POST", &format!("{path}/spending"), paid).await;

    let found = ada.get(&format!("{path}/earned-value")).await;
    let figures =
        |found: &Value| ["budget", "planned", "earned", "actual"].map(|name| found["figures"][name].as_i64().unwrap());
    // £500 finished, 4 of 10 hours of another £500, and £50 of cable. It has cost £800 of time and the cable.
    assert_eq!(figures(&found), [170_000, 55_000, 75_000, 85_000]);
    assert_eq!(found["without_dates"], 50_000);
    let last = found["points"].as_array().unwrap().last().unwrap();
    assert_eq!((&last["day"], &last["planned"], &last["earned"]), (&json!(day(2)), &json!(170_000), &json!(null)));

    // The baseline had half of the second task done by now.
    let baseline = found["baselines"][0]["id"].clone();
    let found = ada.get(&format!("{path}/earned-value?baseline={baseline}&method=half")).await;
    assert_eq!(figures(&found), [170_000, 80_000, 80_000, 85_000]);
    let found = ada.get(&format!("{path}/earned-value?method=finished")).await;
    assert_eq!(figures(&found)[2], 55_000);

    // Cancelled work leaves the plan, but not the cost.
    ada.call("PATCH", &format!("/items/{}", items[1]), json!({ "state_id": category(&project, "cancelled") })).await;
    assert_eq!(figures(&ada.get(&format!("{path}/earned-value")).await), [120_000, 55_000, 55_000, 85_000]);
    ada.add_person("Vic", &project, "viewer").await;
    let vic = server.sign_in("vic@example.com").await;
    vic.refused("GET", &format!("{path}/earned-value"), json!(null), StatusCode::FORBIDDEN, "member").await;
}

#[tokio::test]
async fn upgrading_keeps_every_rate() {
    let folder = Folder::new();
    let path = folder.0.clone();
    let server = Server::open(folder);
    let ada = server.set_up().await;
    ada.call("POST", "/skills", json!({ "name": "Engineer" })).await;
    drop(ada);
    let Server { folder, app, .. } = server;
    drop(app);
    let db = Connection::open(path.join("data.db")).unwrap();
    project_hub::db::add_functions(&db).unwrap();
    db.execute_batch(BACK_TO_16).unwrap();
    db.execute_batch("UPDATE skills SET hourly_rate = 5550, day_rate = 40000; PRAGMA user_version = 16;").unwrap();
    drop(db);

    let server = Server::open(folder);
    let ada = server.sign_in("ada@example.com").await;
    let skill = ada.get("/skills").await[0].clone();
    assert_eq!((&skill["hourly_rate"], &skill["day_rate"]), (&json!(5_550), &json!(40_000)));
    assert_eq!(skill["rates"].as_array().unwrap().len(), 1);
}
