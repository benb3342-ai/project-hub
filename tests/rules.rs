//! Rules that change work by themselves, and limits on moving it between columns.

mod common;

use axum::http::StatusCode;
use common::{Person, Server};
use serde_json::{Value, json};

const WRONG: StatusCode = StatusCode::UNPROCESSABLE_ENTITY;

/// The id of a column in a new project.
fn column(project: &Value, name: &str) -> Value {
    let states = project["states"].as_array().unwrap();
    states.iter().find(|state| state["name"] == name).unwrap()["id"].clone()
}

async fn move_to(person: &Person<'_>, item: &Value, state: &Value) -> Value {
    person.call("PATCH", &format!("/items/{}", item["id"]), json!({ "state_id": state })).await
}

async fn state_of(person: &Person<'_>, item: &Value) -> Value {
    person.get(&format!("/items/by-key/{}", item["key"].as_str().unwrap())).await["state_id"].clone()
}

#[tokio::test]
async fn finishing_all_the_tasks_finishes_the_story() {
    let server = Server::new();
    let ada = server.set_up().await;
    let project = ada.project("WEB").await;
    let (doing, done, cancelled) =
        (column(&project, "In progress"), column(&project, "Done"), column(&project, "Cancelled"));
    let rules = format!("/projects/{}/rules", project["id"]);
    for (name, event, to) in [("Finish", "finished_inside", &done), ("Start", "started_inside", &doing)] {
        ada.call("POST", &rules, json!({ "name": name, "event": event, "changes": { "state_id": to } })).await;
    }

    let epic = ada.item(&project, json!({ "title": "Website", "type": "epic" })).await;
    let story = ada.item(&project, json!({ "title": "Sign in", "parent_id": epic["id"] })).await;
    let task = |title: &str| json!({ "title": title, "type": "task", "parent_id": story["id"] });
    let (one, two) = (ada.item(&project, task("Build")).await, ada.item(&project, task("Test")).await);

    // Starting a task starts the story, which starts the epic.
    move_to(&ada, &one, &doing).await;
    assert_eq!((state_of(&ada, &story).await, state_of(&ada, &epic).await), (doing.clone(), doing.clone()));
    move_to(&ada, &one, &done).await;
    assert_eq!(state_of(&ada, &story).await, doing);
    // Cancelled work isn't waited for.
    move_to(&ada, &two, &cancelled).await;
    assert_eq!((state_of(&ada, &story).await, state_of(&ada, &epic).await), (done.clone(), done.clone()));

    let history = ada.get(&format!("/items/by-key/{}", story["key"].as_str().unwrap())).await["activity"].clone();
    let last = history.as_array().unwrap().iter().find(|line| line["new_value"] == "Done").unwrap().clone();
    assert_eq!(last["user_name"], "The rule “Finish”");
    assert!(ada.get(&rules).await[0]["last_used"].is_string());

    // Reopening a task leaves the finished story alone.
    move_to(&ada, &one, &doing).await;
    assert_eq!(state_of(&ada, &story).await, done);

    // Changing several at once works the same way.
    let other = ada.item(&project, json!({ "title": "Sign out" })).await;
    let task = |title: &str| json!({ "title": title, "type": "task", "parent_id": other["id"] });
    let (a, b) = (ada.item(&project, task("A")).await, ada.item(&project, task("B")).await);
    let many = json!({ "item_ids": [a["id"], b["id"]], "changes": { "state_id": done } });
    ada.call("POST", &format!("/projects/{}/items/change", project["id"]), many).await;
    assert_eq!(state_of(&ada, &other).await, done);
}

#[tokio::test]
async fn rules_can_set_details_and_never_go_round_in_circles() {
    let server = Server::new();
    let ada = server.set_up().await;
    let project = ada.project("WEB").await;
    let grace = ada.add_person("Grace", &project, "member").await;
    let (todo, doing) = (column(&project, "To do"), column(&project, "In progress"));
    let label = json!({ "name": "Triage", "colour": "#ff0000" });
    let label = ada.call("POST", &format!("/projects/{}/labels", project["id"]), label).await["id"].clone();
    let rules = format!("/projects/{}/rules", project["id"]);
    let rule = |name: &str, state: &Value, changes: Value| json!({ "name": name, "event": "moved", "state_id": state, "changes": changes });

    let bugs = json!({ "name": "New bugs", "event": "created", "type": "bug",
        "changes": { "assignee_id": grace, "priority": "high", "label_id": label } });
    let bugs_id = ada.call("POST", &rules, bugs.clone()).await["id"].clone();
    let bug = ada.item(&project, json!({ "title": "It broke", "type": "bug" })).await;
    assert_eq!(
        (&bug["assignee_id"], &bug["priority"], &bug["label_ids"]),
        (&json!(grace), &json!("high"), &json!([label]))
    );
    let story = ada.item(&project, json!({ "title": "A story" })).await;
    assert_eq!(story["assignee_id"], Value::Null);
    let person = server.sign_in("grace@example.com").await;
    let inbox = person.get("/notifications").await.to_string();
    assert!(inbox.contains("It broke"), "{inbox}");

    // Two rules that undo each other stop after one turn each.
    ada.call("POST", &rules, rule("There", &doing, json!({ "state_id": todo }))).await;
    ada.call("POST", &rules, rule("Back", &todo, json!({ "state_id": doing }))).await;
    move_to(&ada, &story, &doing).await;
    assert_eq!(state_of(&ada, &story).await, doing);

    // Someone who has left is skipped, and a rule that is paused does nothing.
    ada.call("DELETE", &format!("/projects/{}/members/{grace}", project["id"]), json!(null)).await;
    let bug = ada.item(&project, json!({ "title": "Again", "type": "bug" })).await;
    assert_eq!((&bug["assignee_id"], &bug["priority"]), (&Value::Null, &json!("high")));
    ada.call("PATCH", &format!("/rules/{bugs_id}"), json!({ "is_paused": true })).await;
    let bug = ada.item(&project, json!({ "title": "Quiet", "type": "bug" })).await;
    assert_eq!(bug["priority"], "none");

    // A column that a rule uses can't be deleted from under it.
    ada.refused("DELETE", &format!("/states/{todo}"), json!(null), StatusCode::CONFLICT, "").await;
    ada.refused("POST", &rules, rule("Stuck", &todo, json!({ "state_id": todo })), WRONG, "different column").await;
    ada.refused("POST", &rules, rule("Nothing", &todo, json!({})), WRONG, "at least one").await;
    ada.refused("POST", &rules, rule("Title", &todo, json!({ "title": "x" })), WRONG, "can't change title").await;
    ada.refused("POST", &rules, bugs, WRONG, "person").await;

    ada.add_person("Mo", &project, "member").await;
    let mo = server.sign_in("mo@example.com").await;
    let new = rule("Mine", &todo, json!({ "priority": "low" }));
    mo.refused("POST", &rules, new, StatusCode::FORBIDDEN, "").await;
    assert_eq!(mo.get(&rules).await.as_array().unwrap().len(), 3);
}

#[tokio::test]
async fn columns_can_limit_who_moves_work_there_and_from_where() {
    let server = Server::new();
    let ada = server.set_up().await;
    let project = ada.project("WEB").await;
    let grace_id = ada.add_person("Grace", &project, "member").await;
    ada.add_person("Mo", &project, "member").await;
    let (grace, mo) = (server.sign_in("grace@example.com").await, server.sign_in("mo@example.com").await);
    let (todo, doing, done) = (column(&project, "To do"), column(&project, "In progress"), column(&project, "Done"));
    let site = json!({ "name": "Site", "kind": "text", "shown_on": ["story"] });
    let site = ada.call("POST", &format!("/projects/{}/fields", project["id"]), site).await["id"].clone();

    let path = format!("/states/{done}");
    let limits = json!({ "comes_from": [doing], "movers": [grace_id], "needs": ["assignee", "checklist", format!("field:{site}")] });
    grace.refused("PATCH", &path, limits.clone(), StatusCode::FORBIDDEN, "").await;
    ada.call("PATCH", &path, limits).await;
    let stored = ada.get("/projects/WEB").await["states"][3].clone();
    assert_eq!((&stored["comes_from"], &stored["movers"]), (&json!([doing]), &json!([grace_id])));

    let story = mo.item(&project, json!({ "title": "Sign in", "checklist": ["Test it"] })).await;
    let item = format!("/items/{}", story["id"]);
    let to_done = json!({ "state_id": done });
    grace.refused("PATCH", &item, to_done.clone(), WRONG, "has to come from In progress").await;
    move_to(&mo, &story, &doing).await;
    mo.refused("PATCH", &item, to_done.clone(), StatusCode::FORBIDDEN, "Only Grace or a project admin").await;
    let words = "it needs someone assigned to it, its checklist ticked off and Site";
    grace.refused("PATCH", &item, to_done.clone(), WRONG, words).await;
    // Dragging a card is held back in the same way, and new work can't be used to get round it.
    let drag = json!({ "before_id": null, "changes": to_done });
    grace.refused("POST", &format!("{item}/move"), drag, WRONG, "it needs").await;
    let new = json!({ "title": "Sneaky", "state_id": done });
    mo.refused("POST", &format!("/projects/{}/items", project["id"]), new, StatusCode::FORBIDDEN, "Only Grace").await;

    // What is missing can be filled in with the same change.
    let line =
        grace.get(&format!("/items/by-key/{}", story["key"].as_str().unwrap())).await["checklist_lines"][0]["id"]
            .clone();
    grace.call("PATCH", &format!("/checklist-lines/{line}"), json!({ "is_done": true })).await;
    let all = json!({ "state_id": done, "assignee_id": grace_id, "field_values": { site.to_string(): "Leeds" } });
    assert_eq!(grace.call("PATCH", &item, all).await["state_id"], done);

    // A task doesn't show the field, so it isn't asked for. Admins can always move work, but by the same steps.
    let task = ada.item(&project, json!({ "title": "Task", "type": "task", "assignee_id": grace_id })).await;
    move_to(&ada, &task, &doing).await;
    move_to(&ada, &task, &done).await;

    // Rules aren't held back.
    let rule = json!({ "name": "Done", "event": "moved", "state_id": todo, "changes": { "state_id": done } });
    ada.call("POST", &format!("/projects/{}/rules", project["id"]), rule).await;
    let other = mo.item(&project, json!({ "title": "Other" })).await;
    assert_eq!(move_to(&mo, &other, &todo).await["state_id"], done);

    // Null takes a limit away, and leaving one out keeps it. Nobody listed leaves only admins.
    ada.call("PATCH", &path, json!({ "comes_from": null, "movers": [], "needs": [] })).await;
    let other = mo.item(&project, json!({ "title": "Third" })).await;
    let item = format!("/items/{}", other["id"]);
    grace.refused("PATCH", &item, to_done.clone(), StatusCode::FORBIDDEN, "Only a project admin").await;
    ada.call("PATCH", &item, to_done).await;
    ada.refused("PATCH", &path, json!({ "needs": ["luck"] }), WRONG, "ask for").await;

    // Deleting a column takes it out of the others' limits.
    let extra = json!({ "name": "Review", "category": "in_progress" });
    let review = ada.call("POST", &format!("/projects/{}/states", project["id"]), extra).await["id"].clone();
    ada.call("PATCH", &path, json!({ "comes_from": [review, doing] })).await;
    ada.call("DELETE", &format!("/states/{review}"), json!(null)).await;
    let states = ada.get("/projects/WEB").await["states"].clone();
    assert_eq!(states[3]["comes_from"], json!([doing]));
}
