//! The sprint report and the velocity chart.

mod common;

use axum::http::StatusCode;
use common::{Folder, Person, Server};
use serde_json::{Value, json};

fn state(project: &Value, name: &str) -> Value {
    project["states"].as_array().unwrap().iter().find(|state| state["name"] == name).unwrap()["id"].clone()
}

async fn sprint(person: &Person<'_>, project: &Value, name: &str, start: &str, end: &str) -> i64 {
    let fields = json!({ "name": name, "start_date": start, "end_date": end });
    person.call("POST", &format!("/projects/{}/sprints", project["id"]), fields).await["id"].as_i64().unwrap()
}

/// Each piece of work as "title outcome", with a + in front of what was added late.
async fn outcomes(person: &Person<'_>, sprint: i64) -> Vec<String> {
    let report = person.get(&format!("/sprints/{sprint}/report")).await;
    assert_eq!(report["is_recorded"], true);
    let describe = |work: &Value| {
        let late = if work["is_planned"] == true { "" } else { "+" };
        format!("{late}{} {}", work["title"].as_str().unwrap_or("?"), work["outcome"].as_str().unwrap())
    };
    report["work"].as_array().unwrap().iter().map(describe).collect()
}

#[tokio::test]
async fn a_report_says_what_became_of_everything_in_the_sprint() {
    let server = Server::new();
    let ada = server.set_up().await;
    let project = ada.project("WEB").await;
    let first = sprint(&ada, &project, "Sprint 1", "2027-01-04", "2027-01-15").await;
    let second = sprint(&ada, &project, "Sprint 2", "2027-01-18", "2027-01-29").await;
    let mut ids = Vec::new();
    for (title, points) in [("Done", 3), ("Carried", 5), ("Dropped", 2), ("Taken out", 1), ("Binned", 8)] {
        let item = ada.item(&project, json!({ "title": title, "points": points, "sprint_id": first })).await;
        ids.push(format!("/items/{}", item["id"]));
    }
    ada.item(&project, json!({ "title": "Large", "type": "epic" })).await;
    assert_eq!(
        ada.get(&format!("/sprints/{first}/report")).await["work"],
        json!([]),
        "nothing is kept before the start"
    );

    ada.call("POST", &format!("/sprints/{first}/start"), json!({})).await;
    let late = ada.item(&project, json!({ "title": "Late", "points": 4, "sprint_id": first })).await;
    ada.call("PATCH", &format!("/items/{}", late["id"]), json!({ "state_id": state(&project, "Done") })).await;
    ada.call("PATCH", &ids[0], json!({ "state_id": state(&project, "Done") })).await;
    ada.call("PATCH", &ids[1], json!({ "points": 6 })).await;
    ada.call("PATCH", &ids[2], json!({ "state_id": state(&project, "Cancelled") })).await;
    ada.call("PATCH", &ids[3], json!({ "sprint_id": null })).await;
    ada.call("DELETE", &ids[4], json!(null)).await;
    let expected =
        ["Done done", "Carried unfinished", "Dropped cancelled", "Taken out removed", "+Late done", "? removed"];
    assert_eq!(outcomes(&ada, first).await, expected);
    assert_eq!(ada.get(&format!("/projects/{}/velocity", project["id"])).await, json!([]), "it is still running");

    // Completing the sprint fixes the report, whatever happens to the work afterwards.
    ada.call("POST", &format!("/sprints/{first}/complete"), json!({ "move_to": second })).await;
    ada.call("PATCH", &ids[0], json!({ "state_id": state(&project, "To do"), "points": 13 })).await;
    ada.call("PATCH", &ids[1], json!({ "state_id": state(&project, "Done") })).await;
    assert_eq!(outcomes(&ada, first).await, expected);
    let report = ada.get(&format!("/sprints/{first}/report")).await;
    assert_eq!((&report["work"][1]["planned_points"], &report["work"][1]["points"]), (&json!(5.0), &json!(6.0)));

    let velocity = ada.get(&format!("/projects/{}/velocity", project["id"])).await;
    assert_eq!(velocity.as_array().unwrap().len(), 1);
    assert_eq!((&velocity[0]["planned_points"], &velocity[0]["done_points"]), (&json!(19.0), &json!(7.0)));
    assert_eq!((&velocity[0]["planned_items"], &velocity[0]["done_items"]), (&json!(5), &json!(2)));

    // Deleting work for good leaves the totals alone.
    ada.call("DELETE", &ids[0], json!(null)).await;
    ada.call("DELETE", &format!("/bin/item/{}", ids[0].trim_start_matches("/items/")), json!(null)).await;
    assert_eq!(ada.get(&format!("/sprints/{first}/report")).await["work"].as_array().unwrap().len(), 6);
    assert_eq!(ada.get(&format!("/projects/{}/velocity", project["id"])).await, velocity);
}

/// Work that has moved to another project must not show its title to people who can't open that project.
#[tokio::test]
async fn reports_keep_to_their_own_project() {
    let server = Server::new();
    let ada = server.set_up().await;
    let (web, secret) = (ada.project("WEB").await, ada.project("SEC").await);
    ada.add_person("Vic", &web, "viewer").await;
    ada.add_person("Zed", &secret, "admin").await;
    let id = sprint(&ada, &web, "Sprint 1", "2027-01-04", "2027-01-15").await;
    let item = ada.item(&web, json!({ "title": "Hush", "sprint_id": id })).await;
    ada.call("POST", &format!("/sprints/{id}/start"), json!({})).await;
    ada.call("POST", &format!("/items/{}/transfer", item["id"]), json!({ "project_id": secret["id"] })).await;

    let vic = server.sign_in("vic@example.com").await;
    assert_eq!(outcomes(&vic, id).await, ["? removed"]);
    let zed = server.sign_in("zed@example.com").await;
    for path in [format!("/sprints/{id}/report"), format!("/projects/{}/velocity", web["id"])] {
        let (status, _) = zed.try_call("GET", &path, json!(null)).await;
        assert!(status == StatusCode::NOT_FOUND || status == StatusCode::FORBIDDEN, "{path}: {status}");
    }
}

#[tokio::test]
async fn upgrading_keeps_old_velocity_and_works_out_a_running_sprint() {
    let server = Server::new();
    let ada = server.set_up().await;
    let project = ada.project("WEB").await;
    let old = sprint(&ada, &project, "Old", "2026-12-01", "2026-12-14").await;
    ada.item(&project, json!({ "title": "Past", "points": 3, "sprint_id": old, "state_id": state(&project, "Done") }))
        .await;
    ada.call("POST", &format!("/sprints/{old}/start"), json!({})).await;
    ada.call("POST", &format!("/sprints/{old}/complete"), json!({})).await;
    let running = sprint(&ada, &project, "Running", "2026-12-15", "2026-12-28").await;
    for title in ["From the start", "Made later", "Put in later"] {
        ada.item(&project, json!({ "title": title, "points": 2, "sprint_id": running })).await;
    }
    ada.call("POST", &format!("/sprints/{running}/start"), json!({})).await;

    let elsewhere = Folder::new();
    std::fs::create_dir_all(&elsewhere.0).unwrap();
    let file = elsewhere.0.join("data.db");
    server.app.db().execute("VACUUM INTO ?", [file.to_str().unwrap()]).unwrap();
    // Take the copy back to how version 13 kept it, with the running sprint begun on 15 December.
    let copy = rusqlite::Connection::open(&file).unwrap();
    copy.execute_batch(common::BACK_TO_16).unwrap();
    copy.execute_batch(
        "DROP TABLE panels;
             DROP TRIGGER item_created;
             DROP TRIGGER item_moved;
             DROP TABLE stays;
             DROP TABLE days_off;
             DROP TABLE retro_cards;
             ALTER TABLE team_members DROP COLUMN time_share;
             DROP TABLE sprint_work;
             UPDATE sprint_days SET day = '2026-12-15' WHERE sprint_id = 2;
             UPDATE items SET created_at = '2026-12-10T09:00:00Z';
             UPDATE items SET created_at = '2026-12-18T09:00:00Z' WHERE title = 'Made later';
             INSERT INTO activity (item_id, user_id, field, new_value, created_at)
                 VALUES (4, 1, 'sprint_id', 'Running', '2026-12-20T09:00:00Z');
             PRAGMA user_version = 13;",
    )
    .unwrap();

    let upgraded = Server::open(elsewhere);
    let ada = upgraded.sign_in("ada@example.com").await;
    let expected = ["From the start unfinished", "+Made later unfinished", "+Put in later unfinished"];
    assert_eq!(outcomes(&ada, running).await, expected);
    assert_eq!(ada.get(&format!("/sprints/{old}/report")).await, json!({ "is_recorded": false, "work": [] }));
    let velocity = ada.get(&format!("/projects/{}/velocity", project["id"])).await;
    assert_eq!((&velocity[0]["planned_points"], &velocity[0]["done_points"]), (&json!(3.0), &json!(3.0)));
}
