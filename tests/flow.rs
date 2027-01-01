//! Where work has been over time: the cumulative flow chart, and how long work takes.

mod common;

use axum::http::StatusCode;
use common::{Folder, Person, Server};
use serde_json::{Value, json};

fn state(project: &Value, name: &str) -> Value {
    project["states"].as_array().unwrap().iter().find(|state| state["name"] == name).unwrap()["id"].clone()
}

async fn move_to(person: &Person<'_>, project: &Value, item: &Value, column: &str) {
    let change = json!({ "state_id": state(project, column) });
    person.call("PATCH", &format!("/items/{}", item["id"]), change).await;
}

/// Gives a work item a past: the columns it has been in, and how many days ago it arrived in each.
fn rewrite(server: &Server, project: &Value, item: &Value, past: &[(&str, i64)]) {
    let db = server.app.db();
    let id = item["id"].as_i64().unwrap();
    let ago = |days: i64| format!("strftime('%Y-%m-%dT12:00:00Z', 'now', '-{days} days')");
    db.execute("DELETE FROM stays WHERE item_id = ?", [id]).unwrap();
    db.execute(&format!("UPDATE items SET created_at = {} WHERE id = ?", ago(past[0].1)), [id]).unwrap();
    for (index, (column, days)) in past.iter().enumerate() {
        let until = past.get(index + 1).map_or("NULL".to_owned(), |next| ago(next.1));
        let sql = format!("INSERT INTO stays (item_id, state_id, since, until) VALUES (?, ?, {}, {until})", ago(*days));
        db.execute(&sql, [id, state(project, column).as_i64().unwrap()]).unwrap();
    }
}

/// The counts for one column, from the first day to today.
async fn counts(person: &Person<'_>, project: &Value, days: i64, column: &str) -> Value {
    let flow = person.get(&format!("/projects/{}/flow?days={days}", project["id"])).await;
    flow["columns"][state(project, column).to_string()].clone()
}

#[tokio::test]
async fn every_way_of_moving_work_is_remembered() {
    let server = Server::new();
    let ada = server.set_up().await;
    let (web, ops) = (ada.project("WEB").await, ada.project("OPS").await);
    let stays = |item: &Value| -> Vec<(i64, bool)> {
        let db = server.app.db();
        let mut found =
            db.prepare("SELECT state_id, until IS NULL FROM stays WHERE item_id = ? ORDER BY rowid").unwrap();
        let rows = found.query_map([item["id"].as_i64()], |row| Ok((row.get(0)?, row.get(1)?))).unwrap();
        rows.map(Result::unwrap).collect()
    };
    let id = |project: &Value, name: &str| state(project, name).as_i64().unwrap();

    // Work made for a later column has only been in that one.
    let item = ada.item(&web, json!({ "title": "Rack", "state_id": state(&web, "To do") })).await;
    assert_eq!(stays(&item), [(id(&web, "To do"), true)]);

    // Otherwise the moves below would happen in the same second, which counts as passing through.
    let earlier = || server.app.db().execute("UPDATE stays SET since = '2026-01-01T09:00:00Z'", []).unwrap();
    earlier();
    let many = json!({ "item_ids": [item["id"]], "changes": { "state_id": state(&web, "Done") } });
    ada.call("POST", &format!("/projects/{}/items/change", web["id"]), many).await;
    assert_eq!(stays(&item), [(id(&web, "To do"), false), (id(&web, "Done"), true)]);
    earlier();
    ada.call("POST", &format!("/items/{}/transfer", item["id"]), json!({ "project_id": ops["id"] })).await;
    assert_eq!(stays(&item).last(), Some(&(id(&ops, "Done"), true)));
    assert_eq!(stays(&item).len(), 3);

    // Changing something else isn't a move.
    ada.call("PATCH", &format!("/items/{}", item["id"]), json!({ "title": "Racks" })).await;
    assert_eq!(stays(&item).len(), 3);
}

#[tokio::test]
async fn the_flow_chart_counts_work_in_each_column_each_day() {
    let server = Server::new();
    let ada = server.set_up().await;
    let project = ada.project("WEB").await;
    let path = format!("/projects/{}/flow?days=30", project["id"]);
    assert_eq!(ada.get(&path).await["columns"], json!({}), "there is no work yet");

    let mut items = Vec::new();
    for title in ["Slow", "Quick", "Old", "Dropped", "Binned"] {
        items.push(ada.item(&project, json!({ "title": title })).await);
    }
    ada.item(&project, json!({ "title": "Large", "type": "epic" })).await;
    for (item, column) in items.iter().zip(["In progress", "Done", "Done", "Cancelled", "In progress"]) {
        move_to(&ada, &project, item, column).await;
    }
    rewrite(&server, &project, &items[0], &[("To do", 3), ("In progress", 1)]);
    rewrite(&server, &project, &items[1], &[("To do", 2), ("In progress", 1), ("Done", 0)]);
    rewrite(&server, &project, &items[2], &[("To do", 90), ("Done", 60)]);
    rewrite(&server, &project, &items[3], &[("To do", 2), ("Cancelled", 1)]);
    ada.call("DELETE", &format!("/items/{}", items[4]["id"]), json!(null)).await;

    // Work finished before the period is left out, and so is what was cancelled, deleted or larger.
    assert_eq!(counts(&ada, &project, 4, "To do").await, json!([1, 3, 0, 0]));
    assert_eq!(counts(&ada, &project, 4, "In progress").await, json!([0, 0, 2, 1]));
    assert_eq!(counts(&ada, &project, 4, "Done").await, json!([0, 0, 0, 1]));
    assert_eq!(counts(&ada, &project, 4, "Cancelled").await, Value::Null);

    // A long period begins the day before the first work.
    let everything = counts(&ada, &project, 180, "Done").await;
    assert_eq!(everything.as_array().unwrap().len(), 92);
    assert_eq!((&everything[0], &everything[31], &everything[91]), (&json!(0), &json!(1), &json!(2)));

    // Deleting a column counts its past in the most similar one.
    let new = json!({ "name": "Review", "category": "in_progress" });
    ada.call("POST", &format!("/projects/{}/states", project["id"]), new).await;
    let changed = ada.get("/projects/WEB").await;
    rewrite(&server, &changed, &items[1], &[("To do", 3), ("Review", 2), ("Done", 0)]);
    ada.call("DELETE", &format!("/states/{}", state(&changed, "Review")), json!(null)).await;
    assert_eq!(counts(&ada, &project, 4, "In progress").await, json!([0, 1, 2, 1]));

    ada.refused(
        "GET",
        &format!("/projects/{}/flow?days=0", project["id"]),
        json!(null),
        StatusCode::UNPROCESSABLE_ENTITY,
        "366",
    )
    .await;
}

#[tokio::test]
async fn times_run_from_asked_for_and_started_to_finished() {
    let server = Server::new();
    let ada = server.set_up().await;
    let project = ada.project("WEB").await;
    let mut items = Vec::new();
    for title in
        ["Simple", "Reopened", "Two done columns", "Never started", "Long ago", "Unfinished", "Added when finished"]
    {
        items.push(ada.item(&project, json!({ "title": title, "state_id": state(&project, "Done") })).await);
    }
    let new = json!({ "name": "Released", "category": "done" });
    ada.call("POST", &format!("/projects/{}/states", project["id"]), new).await;
    let project = ada.get("/projects/WEB").await;
    move_to(&ada, &project, &items[5], "In progress").await;
    rewrite(&server, &project, &items[0], &[("To do", 9), ("In progress", 5), ("Done", 3)]);
    let reopened = [("To do", 9), ("In progress", 8), ("Done", 7), ("In progress", 4), ("Done", 2)];
    rewrite(&server, &project, &items[1], &reopened);
    rewrite(&server, &project, &items[2], &[("To do", 9), ("In progress", 8), ("Done", 6), ("Released", 1)]);
    rewrite(&server, &project, &items[3], &[("To do", 9), ("Done", 4)]);
    rewrite(&server, &project, &items[4], &[("To do", 90), ("In progress", 80), ("Done", 70)]);
    rewrite(&server, &project, &items[5], &[("To do", 9), ("In progress", 5)]);

    let found = ada.get(&format!("/projects/{}/times?days=30", project["id"])).await;
    let today: i64 = server.app.db().query_row("SELECT unixepoch('now') / 86400", [], |row| row.get(0)).unwrap();
    let ago = |time: &Value| {
        let day = |text| server.app.db().query_row("SELECT unixepoch(?) / 86400", [text], |row| row.get::<_, i64>(0));
        time.as_str().map(|text| today - day(text).unwrap())
    };
    let summary: Vec<_> = found
        .as_array()
        .unwrap()
        .iter()
        .map(|work| {
            let index = items.iter().position(|item| item["id"] == work["id"]).unwrap();
            (index, ago(&work["asked_at"]), ago(&work["started_at"]), ago(&work["finished_at"]))
        })
        .collect();
    let expected = [
        (2, Some(9), Some(8), Some(6)),
        (3, Some(9), None, Some(4)),
        (0, Some(9), Some(5), Some(3)),
        (1, Some(9), Some(8), Some(2)),
    ];
    assert_eq!(summary, expected);

    // Only people in the project can see either chart.
    ada.call("POST", "/users", json!({ "name": "Zed", "email": "zed@example.com", "password": common::PASSWORD }))
        .await;
    let zed = server.sign_in("zed@example.com").await;
    for chart in ["flow", "times"] {
        let (status, _) =
            zed.try_call("GET", &format!("/projects/{}/{chart}?days=30", project["id"]), json!(null)).await;
        assert!(status == StatusCode::NOT_FOUND || status == StatusCode::FORBIDDEN, "{chart}: {status}");
    }
}

/// An upgrade fills in the charts from each work item's history, and gives the project a dashboard.
#[tokio::test]
async fn upgrading_works_out_the_past() {
    let server = Server::new();
    let ada = server.set_up().await;
    let project = ada.project("WEB").await;
    for title in ["Never moved", "Moved", "Through a lost column"] {
        ada.item(&project, json!({ "title": title })).await;
    }
    let elsewhere = Folder::new();
    std::fs::create_dir_all(&elsewhere.0).unwrap();
    let file = elsewhere.0.join("data.db");
    server.app.db().execute("VACUUM INTO ?", [file.to_str().unwrap()]).unwrap();
    // Take the copy back to how version 15 kept it.
    let old = rusqlite::Connection::open(&file).unwrap();
    old.execute_batch(common::BACK_TO_16).unwrap();
    old.execute_batch(
            "DROP TABLE panels;
             DROP TRIGGER item_created;
             DROP TRIGGER item_moved;
             DROP TABLE stays;
             UPDATE items SET created_at = '2026-01-01T09:00:00Z', state_since = '2026-01-01T09:00:00Z';
             UPDATE items SET state_since = '2026-03-01T09:00:00Z', state_id = (SELECT id FROM states WHERE name = 'Done')
                 WHERE id IN (2, 3);
             INSERT INTO activity (item_id, user_id, field, old_value, new_value, created_at) VALUES
                 (2, 1, 'state_id', 'To do', 'In progress', '2026-02-01T09:00:00Z'),
                 (2, 1, 'state_id', 'In progress', 'Done', '2026-03-01T09:00:00Z'),
                 (3, 1, 'state_id', 'Lost', 'In progress', '2026-02-01T09:00:00Z'),
                 (3, 1, 'state_id', 'In progress', 'Lost', '2026-02-10T09:00:00Z'),
                 (3, 1, 'state_id', 'Lost', 'Done', '2026-03-01T09:00:00Z');
             PRAGMA user_version = 15;",
        )
        .unwrap();

    let upgraded = Server::open(elsewhere);
    let stays: Vec<String> = upgraded
        .app
        .db()
        .prepare(
            "SELECT item_id || ' ' || name || ' ' || substr(since, 6, 5) || ' ' || coalesce(substr(until, 6, 5), 'now')
             FROM stays JOIN states ON states.id = state_id ORDER BY item_id, since",
        )
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    let expected = [
        "1 Backlog 01-01 now",
        "2 To do 01-01 02-01",
        "2 In progress 02-01 03-01",
        "2 Done 03-01 now",
        "3 Backlog 01-01 02-01",
        "3 In progress 02-01 03-01",
        "3 Done 03-01 now",
    ];
    assert_eq!(stays, expected);

    // Old projects get the same dashboard as new ones.
    let ada = upgraded.sign_in("ada@example.com").await;
    let without_ids = |project: &Value| {
        let mut panels = project["panels"].clone();
        panels.as_array_mut().unwrap().iter_mut().for_each(|panel| panel["id"] = json!(null));
        panels
    };
    let (old, new) = (ada.get("/projects/WEB").await, ada.project("NEW").await);
    assert_eq!(without_ids(&old), without_ids(&new));
    assert_eq!(new["panels"].as_array().unwrap().len(), 5);
}
