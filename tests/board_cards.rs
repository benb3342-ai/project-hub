//! What the board shows about cards and columns: age, colours and each column's definition of done.

mod common;

use axum::http::StatusCode;
use common::{Folder, Person, Server};
use serde_json::{Value, json};

const WRONG: StatusCode = StatusCode::UNPROCESSABLE_ENTITY;
const LONG_AGO: &str = "2026-01-01T09:00:00Z";

fn state(project: &Value, name: &str) -> Value {
    project["states"].as_array().unwrap().iter().find(|state| state["name"] == name).unwrap().clone()
}

async fn listed(person: &Person<'_>, project: &Value, id: &Value) -> Value {
    let items = person.get(&format!("/projects/{}/items", project["id"])).await;
    items.as_array().unwrap().iter().find(|item| item["id"] == *id).unwrap().clone()
}

/// Makes everything look as if it reached its column long ago.
fn age_everything(server: &Server) {
    server.app.db().execute("UPDATE items SET state_since = ?", [LONG_AGO]).unwrap();
}

#[tokio::test]
async fn age_starts_again_only_when_work_changes_column() {
    let server = Server::new();
    let ada = server.set_up().await;
    let project = ada.project("WEB").await;
    let other = ada.project("OPS").await;
    let item = ada.item(&project, json!({ "title": "Rack" })).await;
    assert_eq!(item["state_since"], item["created_at"]);
    age_everything(&server);
    let path = format!("/items/{}", item["id"]);
    let (todo, doing) = (&state(&project, "To do")["id"], &state(&project, "In progress")["id"]);
    let since = async || ada.get(&format!("/items/by-key/{}", "WEB-1")).await["state_since"].clone();

    ada.call("PATCH", &path, json!({ "title": "Racks", "state_id": item["state_id"] })).await;
    ada.call("POST", &format!("{path}/move"), json!({ "before_id": null })).await;
    assert_eq!(since().await, LONG_AGO);

    ada.call("POST", &format!("{path}/move"), json!({ "before_id": null, "changes": { "state_id": todo } })).await;
    assert_ne!(since().await, LONG_AGO);
    age_everything(&server);
    let many = format!("/projects/{}/items/change", project["id"]);
    ada.call("POST", &many, json!({ "item_ids": [item["id"]], "changes": { "state_id": doing } })).await;
    assert_ne!(since().await, LONG_AGO);

    // A copy is new. Moving to a column of the same name in another project isn't a change of column.
    age_everything(&server);
    let copy = ada.call("POST", &format!("{path}/copy"), json!({ "title": "Another" })).await;
    assert_ne!(copy["state_since"], LONG_AGO);
    ada.call("POST", &format!("{path}/transfer"), json!({ "project_id": other["id"] })).await;
    assert_eq!(since().await, LONG_AGO);
}

#[tokio::test]
async fn work_is_blocked_while_it_waits_for_something_unfinished() {
    let server = Server::new();
    let ada = server.set_up().await;
    let project = ada.project("WEB").await;
    let rack = ada.item(&project, json!({ "title": "Fit the rack" })).await;
    let server_item = ada.item(&project, json!({ "title": "Fit the server" })).await;
    let blocked = async || listed(&ada, &project, &server_item["id"]).await["is_blocked"].clone();
    assert_eq!(blocked().await, false);

    let link = format!("/items/{}/waits-for/{}", server_item["id"], rack["id"]);
    ada.call("PUT", &link, json!(null)).await;
    assert_eq!(blocked().await, true);
    assert_eq!(listed(&ada, &project, &rack["id"]).await["is_blocked"], false);

    let path = format!("/items/{}", rack["id"]);
    for (column, expected) in [("Done", false), ("In progress", true), ("Cancelled", false), ("To do", true)] {
        ada.call("PATCH", &path, json!({ "state_id": state(&project, column)["id"] })).await;
        assert_eq!(blocked().await, expected, "waiting for work in {column}");
    }
    // Work in the bin holds nothing up.
    ada.call("DELETE", &path, json!(null)).await;
    assert_eq!(blocked().await, false);
}

#[tokio::test]
async fn admins_choose_the_colours_and_the_definition_of_done() {
    let server = Server::new();
    let ada = server.set_up().await;
    let project = ada.project("WEB").await;
    ada.add_person("Mel", &project, "member").await;
    let mel = server.sign_in("mel@example.com").await;
    assert_eq!(project["card_colours"], json!({ "blocked": "red", "overdue": "amber", "urgent": "purple" }));
    assert_eq!(state(&project, "To do")["definition_of_done"], "");

    let path = format!("/projects/{}", project["id"]);
    // Each colour is changed by itself, so two people choosing at once don't undo each other.
    let colours = json!({ "blocked": "pink", "overdue": null, "urgent": "purple" });
    ada.call("PATCH", &path, json!({ "card_colours": { "blocked": "pink" } })).await;
    ada.call("PATCH", &path, json!({ "card_colours": { "overdue": null } })).await;
    ada.call("PATCH", &path, json!({ "name": "Website" })).await;
    let bad = json!({ "card_colours": { "blocked": "red; x" } });
    ada.refused("PATCH", &path, bad, WRONG, "colour").await;
    ada.refused("PATCH", &path, json!({ "card_colours": { "late": "red" } }), WRONG, "reason").await;
    mel.refused("PATCH", &path, json!({ "card_colours": colours }), StatusCode::FORBIDDEN, "").await;
    assert_eq!(mel.get("/projects/WEB").await["card_colours"], colours);

    let column = format!("/states/{}", state(&project, "In progress")["id"]);
    ada.call("PATCH", &column, json!({ "definition_of_done": " Tested\nLabelled \n" })).await;
    ada.call("PATCH", &column, json!({ "wip_limit": 4 })).await;
    ada.refused("PATCH", &column, json!({ "definition_of_done": "x".repeat(2001) }), WRONG, "under 2000").await;
    mel.refused("PATCH", &column, json!({ "definition_of_done": "" }), StatusCode::FORBIDDEN, "").await;
    let doing = state(&mel.get("/projects/WEB").await, "In progress");
    assert_eq!(doing["definition_of_done"], "Tested\nLabelled");
    ada.call("PATCH", &column, json!({ "definition_of_done": "" })).await;
    assert_eq!(state(&ada.get("/projects/WEB").await, "In progress")["definition_of_done"], "");
}

/// Work that was there before the upgrade shows its real age, taken from its history.
#[tokio::test]
async fn upgrading_works_out_how_long_work_has_been_in_its_column() {
    let server = Server::new();
    let ada = server.set_up().await;
    let project = ada.project("WEB").await;
    for title in ["Never moved", "Moved"] {
        ada.item(&project, json!({ "title": title })).await;
    }
    let elsewhere = Folder::new();
    std::fs::create_dir_all(&elsewhere.0).unwrap();
    server.app.db().execute("VACUUM INTO ?", [elsewhere.0.join("data.db").to_str().unwrap()]).unwrap();

    // Take the copy back to how version 12 kept it.
    let old = rusqlite::Connection::open(elsewhere.0.join("data.db")).unwrap();
    old.execute_batch(common::BACK_TO_16).unwrap();
    old.execute_batch(
        "DROP TABLE panels;
         DROP TRIGGER item_created;
         DROP TRIGGER item_moved;
         DROP TABLE stays;
         DROP TABLE days_off;
         DROP TABLE retro_cards;
         ALTER TABLE team_members DROP COLUMN time_share;
         DROP TABLE sprint_work;
         ALTER TABLE items DROP COLUMN state_since;
         ALTER TABLE states DROP COLUMN definition_of_done;
         ALTER TABLE projects DROP COLUMN card_colours;
         UPDATE items SET created_at = '2026-01-01T09:00:00Z';
         INSERT INTO activity (item_id, user_id, field, old_value, new_value, created_at) VALUES
             (2, 1, 'state_id', 'Backlog', 'To do', '2026-02-01T09:00:00Z'),
             (2, 1, 'state_id', 'To do', 'In progress', '2026-03-01T09:00:00Z'),
             (2, 1, 'points', NULL, '3', '2026-04-01T09:00:00Z');
         PRAGMA user_version = 12;",
    )
    .unwrap();
    drop(old);

    let upgraded = Server::open(elsewhere);
    let ada = upgraded.sign_in("ada@example.com").await;
    assert_eq!(ada.get("/items/by-key/WEB-1").await["state_since"], "2026-01-01T09:00:00Z");
    assert_eq!(ada.get("/items/by-key/WEB-2").await["state_since"], "2026-03-01T09:00:00Z");
}
