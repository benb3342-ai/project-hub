//! What-if plans, and levelling the workload.

mod common;

use axum::http::StatusCode;
use common::{Person, Server};
use serde_json::{Value, json};

const WRONG: StatusCode = StatusCode::UNPROCESSABLE_ENTITY;

async fn dates(person: &Person<'_>, item: &Value) -> String {
    let item = person.get(&format!("/items/by-key/{}", item["key"].as_str().unwrap())).await;
    format!("{} {}", item["start_date"].as_str().unwrap_or("none"), item["due_date"].as_str().unwrap_or("none"))
}

/// The changes a what-if plan makes, as lines of text.
async fn changes(person: &Person<'_>, project: &Value, plan: &Value) -> Vec<String> {
    let timeline = person.get(&format!("/projects/{}/timeline?plan={plan}", project["id"])).await;
    let changes = timeline["what_if"]["changes"].as_array().unwrap();
    let line = |change: &Value| {
        format!(
            "{} {} {} {}",
            change["item_id"],
            change["start_date"].as_str().unwrap(),
            change["due_date"].as_str().unwrap(),
            change["slip"]
        )
    };
    changes.iter().map(line).collect()
}

#[tokio::test]
async fn a_plan_can_be_tried_before_it_is_real() {
    let server = Server::new();
    let ada = server.set_up().await;
    let (project, other) = (ada.project("WEB").await, ada.project("OPS").await);
    for (name, role) in [("Grace", "member"), ("Mel", "member"), ("Vic", "viewer")] {
        ada.add_person(name, &project, role).await;
    }
    let grace = server.sign_in("grace@example.com").await;
    let mel = server.sign_in("mel@example.com").await;
    let vic = server.sign_in("vic@example.com").await;
    // 4 January 2027 is a Monday.
    let dated = |title: &str, start: &str, due: &str| json!({ "title": title, "start_date": start, "due_date": due });
    let first = ada.item(&project, dated("First", "2027-01-04", "2027-01-05")).await;
    let second = ada.item(&project, dated("Second", "2027-01-06", "2027-01-07")).await;
    let undated = ada.item(&project, json!({ "title": "Third", "hours": 7 })).await;
    let elsewhere = ada.item(&other, json!({ "title": "Elsewhere" })).await;
    ada.call("PUT", &format!("/items/{}/waits-for/{}", second["id"], first["id"]), json!(null)).await;

    let path = format!("/projects/{}", project["id"]);
    vic.refused("POST", &format!("{path}/what-if-plans"), json!({ "name": "x" }), StatusCode::FORBIDDEN, "").await;
    let plan =
        grace.call("POST", &format!("{path}/what-if-plans"), json!({ "name": "A week later" })).await["id"].clone();
    vic.refused("GET", &format!("{path}/timeline?plan={plan}"), json!(null), StatusCode::FORBIDDEN, "").await;
    assert_eq!(vic.get(&format!("{path}/timeline")).await["what_if_plans"], json!([]));
    let wrong_project = format!("/projects/{}/timeline?plan={plan}", other["id"]);
    ada.refused("GET", &wrong_project, json!(null), StatusCode::NOT_FOUND, "").await;

    // Moving one thing in the plan, then everything that waits for it.
    let of = |item: &Value| format!("/what-if-plans/{plan}/items/{}", item["id"]);
    let later = json!({ "start_date": "2027-01-11", "due_date": "2027-01-12" });
    grace.call("PUT", &of(&first), later.clone()).await;
    grace.refused("PUT", &of(&elsewhere), later, StatusCode::NOT_FOUND, "").await;
    grace
        .refused("PUT", &of(&first), json!({ "start_date": "2027-01-11", "due_date": null }), WRONG, "start date")
        .await;
    assert_eq!(ada.get(&format!("{path}/timeline?plan={plan}")).await["dependencies"][0]["is_clash"], true);
    assert_eq!(ada.get(&format!("{path}/timeline")).await["dependencies"][0]["is_clash"], false);
    let request = json!({ "plan_id": plan, "item_ids": [undated["id"]], "from": "2027-01-04" });
    assert_eq!(grace.call("POST", &format!("{path}/schedule"), request).await["changed"], 2);
    let expected = [
        format!("{} 2027-01-04 2027-01-04 null", undated["id"]),
        format!("{} 2027-01-11 2027-01-12 5", first["id"]),
        format!("{} 2027-01-13 2027-01-14 5", second["id"]),
    ];
    assert_eq!(changes(&ada, &project, &plan).await, expected);
    let timeline = ada.get(&format!("{path}/timeline?plan={plan}")).await;
    assert_eq!(
        (&timeline["critical_path"]["end"], &timeline["what_if"]["real_end"]),
        (&json!("2027-01-14"), &json!("2027-01-07"))
    );

    // Nothing real has moved yet.
    assert_eq!(dates(&ada, &first).await, "2027-01-04 2027-01-05");
    assert_eq!(dates(&ada, &undated).await, "none none");

    // Put one thing back, then use the rest.
    grace.call("DELETE", &of(&undated), json!(null)).await;
    mel.refused("DELETE", &format!("/what-if-plans/{plan}"), json!(null), StatusCode::FORBIDDEN, "made this plan")
        .await;
    assert_eq!(mel.call("POST", &format!("/what-if-plans/{plan}/apply"), json!(null)).await["changed"], 2);
    assert_eq!(dates(&ada, &first).await, "2027-01-11 2027-01-12");
    assert_eq!(dates(&ada, &second).await, "2027-01-13 2027-01-14");
    assert_eq!(dates(&ada, &undated).await, "none none");
    let history = ada.get("/items/by-key/WEB-1").await["activity"].clone();
    assert_eq!((&history[0]["user_name"], &history[0]["new_value"]), (&json!("Mel"), &json!("2027-01-11")));
    assert_eq!(ada.get(&format!("{path}/timeline")).await["what_if_plans"], json!([]));
}

#[tokio::test]
async fn nobody_stays_double_booked() {
    let server = Server::new();
    let ada = server.set_up().await;
    let (project, other) = (ada.project("WEB").await, ada.project("OPS").await);
    let grace = ada.add_person("Grace", &project, "member").await;
    let alan = ada.add_person("Alan", &project, "member").await;
    ada.call("PUT", &format!("/projects/{}/members/{grace}", other["id"]), json!({ "role": "member" })).await;
    let doing = project["states"].as_array().unwrap().iter().find(|state| state["category"] == "in_progress").unwrap()
        ["id"]
        .clone();
    let add = async |project: &Value, title: &str, start: &str, due: &str, rest: Value| {
        let mut new = json!({ "title": title, "start_date": start, "due_date": due, "assignee_id": grace });
        new.as_object_mut().unwrap().extend(rest.as_object().unwrap().clone());
        ada.item(project, new).await
    };
    // All of these want Grace from Monday 4 January 2027.
    let urgent = add(&project, "Urgent", "2027-01-04", "2027-01-05", json!({ "priority": "urgent" })).await;
    let started = add(&project, "Started", "2027-01-04", "2027-01-04", json!({ "state_id": doing })).await;
    let low = add(&project, "Low", "2027-01-04", "2027-01-05", json!({ "priority": "low" })).await;
    let after = add(&project, "After", "2027-01-06", "2027-01-06", json!({ "assignee_id": alan })).await;
    let fine =
        add(&project, "Someone else's", "2027-01-04", "2027-01-08", json!({ "assignee_id": alan, "hours": 2 })).await;
    add(&other, "Elsewhere", "2027-01-07", "2027-01-07", json!({})).await;
    ada.call("PUT", &format!("/items/{}/waits-for/{}", after["id"], low["id"]), json!(null)).await;

    let level = format!("/projects/{}/level", project["id"]);
    let found = ada.call("POST", &level, json!({ "from": "2027-01-04" })).await;
    let plan = found["plan_id"].clone();
    // Started work keeps Monday, urgent work gets Tuesday and Wednesday, and Thursday is for the other project.
    let expected = [
        format!("{} 2027-01-05 2027-01-06 1", urgent["id"]),
        format!("{} 2027-01-08 2027-01-11 4", low["id"]),
        format!("{} 2027-01-12 2027-01-12 4", after["id"]),
    ];
    assert_eq!(changes(&ada, &project, &plan).await, expected);
    assert_eq!(dates(&ada, &urgent).await, "2027-01-04 2027-01-05");
    for item in [&started, &fine] {
        assert!(!expected.iter().any(|line| line.starts_with(&format!("{} ", item["id"]))));
    }

    // Once it is level, there is nothing more to do, and no empty plan is made.
    let again = json!({ "from": "2027-01-04", "plan_id": plan });
    assert_eq!(ada.call("POST", &level, again).await["changed"], 0);
    ada.call("POST", &format!("/what-if-plans/{plan}/apply"), json!(null)).await;
    assert_eq!(
        ada.call("POST", &level, json!({ "from": "2027-01-04" })).await,
        json!({ "plan_id": null, "changed": 0 })
    );

    // Two pieces that each need half of a day fit side by side.
    for title in ["Morning", "Afternoon"] {
        add(&project, title, "2027-01-18", "2027-01-18", json!({ "hours": 3.5 })).await;
    }
    assert_eq!(ada.call("POST", &level, json!({ "from": "2027-01-04" })).await["changed"], 0);
}
