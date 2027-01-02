//! Releases, modules, and goals that span projects.

mod common;

use axum::http::StatusCode;
use common::Server;
use serde_json::{Value, json};

fn state(project: &Value, name: &str) -> Value {
    project["states"].as_array().unwrap().iter().find(|state| state["name"] == name).unwrap()["id"].clone()
}

#[tokio::test]
async fn unfinished_work_moves_to_the_next_release() {
    let server = Server::new();
    let ada = server.set_up().await;
    let web = ada.project("WEB").await;
    let releases = format!("/projects/{}/releases", web["id"]);
    let first = ada.call("POST", &releases, json!({ "name": "1.0", "date": "2027-02-01" })).await["id"].clone();
    let second = ada.call("POST", &releases, json!({ "name": "1.1" })).await["id"].clone();
    ada.refused("POST", &releases, json!({ "name": "1.0" }), StatusCode::CONFLICT, "already in use").await;

    // An epic in the release, with one story finished and one not.
    let epic = ada.item(&web, json!({ "title": "Sign in", "type": "epic", "release_id": first })).await;
    let done = state(&web, "Done");
    let story = json!({ "title": "Password", "type": "story", "parent_id": epic["id"], "state_id": done });
    let finished = ada.item(&web, story).await;
    let left = ada.item(&web, json!({ "title": "Two-step", "type": "story", "parent_id": epic["id"] })).await;
    let other = ada.item(&web, json!({ "title": "Logo", "type": "task", "release_id": first, "state_id": done })).await;

    // Work that the person releasing it can't see moves on as well.
    ada.add_person("Grace", &web, "member").await;
    let grace = server.sign_in("grace@example.com").await;
    let secret = json!({ "title": "Secret", "type": "task", "release_id": first, "is_private": true });
    let secret = ada.item(&web, secret).await;

    let ship = format!("/releases/{first}/ship");
    let day = json!("2027-02-03");
    let wrong = json!({ "released_on": day, "move_to": first });
    grace.refused("POST", &ship, wrong, StatusCode::UNPROCESSABLE_ENTITY, "another release").await;
    let moved = grace.call("POST", &ship, json!({ "released_on": day, "move_to": second })).await;
    assert_eq!(moved["moved"], 2);
    grace.refused("POST", &ship, json!({ "released_on": day, "move_to": null }), StatusCode::CONFLICT, "already").await;

    let items = ada.get(&format!("/projects/{}/items", web["id"])).await;
    let release = |item: &Value| {
        items.as_array().unwrap().iter().find(|row| row["id"] == item["id"]).unwrap()["release_id"].clone()
    };
    assert_eq!(release(&epic), second);
    assert_eq!(release(&secret), second);
    // The finished story went out in the first, though its epic has moved on. The other goes wherever the epic does.
    assert_eq!(release(&finished), first);
    assert_eq!(release(&left), json!(null));
    assert_eq!(release(&other), first);

    let web = ada.get("/projects/WEB").await;
    assert_eq!(web["releases"][0]["name"], "1.1");
    assert_eq!(web["releases"][1]["released_on"], "2027-02-03");
    let one = format!("/releases/{first}");
    ada.call("PATCH", &one, json!({ "notes": "## New\n\n- Password", "released_on": null })).await;
    let release = ada.get(&one).await;
    assert_eq!(release["notes"], "## New\n\n- Password");
    assert_eq!(release["released_on"], json!(null));
    assert_eq!(release["date"], "2027-02-01");
    ada.refused("PATCH", &one, json!({ "id": 7 }), StatusCode::UNPROCESSABLE_ENTITY, "can't be changed").await;
}

#[tokio::test]
async fn modules_follow_work_to_a_project_that_has_the_same_one() {
    let server = Server::new();
    let ada = server.set_up().await;
    let (web, ops) = (ada.project("WEB").await, ada.project("OPS").await);
    let module = |project: &Value| format!("/projects/{}/modules", project["id"]);
    let billing = ada.call("POST", &module(&web), json!({ "name": "Billing", "lead_id": 1 })).await["id"].clone();
    let lonely = ada.call("POST", &module(&web), json!({ "name": "Kiosk" })).await["id"].clone();
    let theirs = ada.call("POST", &module(&ops), json!({ "name": "billing" })).await["id"].clone();
    ada.refused(
        "POST",
        &module(&web),
        json!({ "name": "X", "lead_id": 99 }),
        StatusCode::UNPROCESSABLE_ENTITY,
        "in this project",
    )
    .await;

    let invoice = ada.item(&web, json!({ "title": "Invoices", "module_id": billing })).await;
    let screen = ada.item(&web, json!({ "title": "Screen", "module_id": lonely })).await;
    let wrong = json!({ "title": "Wrong", "module_id": theirs });
    let items = format!("/projects/{}/items", web["id"]);
    ada.refused("POST", &items, wrong, StatusCode::UNPROCESSABLE_ENTITY, "isn't available").await;
    for item in [&invoice, &screen] {
        let to = json!({ "project_id": ops["id"] });
        ada.call("POST", &format!("/items/{}/transfer", item["id"]), to).await;
    }
    let moved = ada.get(&format!("/projects/{}/items", ops["id"])).await;
    assert_eq!(moved[0]["module_id"], theirs);
    assert_eq!(moved[1]["module_id"], json!(null));

    // Deleting one leaves its work.
    ada.call("DELETE", &format!("/modules/{theirs}"), json!(null)).await;
    assert_eq!(ada.get(&format!("/projects/{}/items", ops["id"])).await[0]["module_id"], json!(null));
}

#[tokio::test]
async fn goals_count_work_in_every_project() {
    let server = Server::new();
    let ada = server.set_up().await;
    let (web, ops) = (ada.project("WEB").await, ada.project("OPS").await);
    ada.add_person("Grace", &web, "member").await;
    ada.add_person("Mo", &ops, "viewer").await;
    let (grace, mo) = (server.sign_in("grace@example.com").await, server.sign_in("mo@example.com").await);

    let epic = ada.item(&web, json!({ "title": "Help pages", "type": "epic" })).await;
    for name in ["Done", "To do", "Cancelled"] {
        let story = json!({ "title": name, "type": "story", "parent_id": epic["id"], "state_id": state(&web, name) });
        ada.item(&web, story).await;
    }
    let elsewhere =
        ada.item(&ops, json!({ "title": "New phone line", "type": "task", "due_date": "2027-03-01" })).await;

    let new = json!({
        "name": "Fewer support calls",
        "due_date": "2027-06-30",
        "measures": [{ "name": "Calls a week", "start": 40, "target": 10 }],
    });
    mo.refused("POST", "/goals", new.clone(), StatusCode::FORBIDDEN, "change work").await;
    let goal = grace.call("POST", "/goals", new.clone()).await["id"].clone();
    let path = format!("/goals/{goal}");
    for item in [&epic, &elsewhere] {
        ada.call("PUT", &format!("{path}/items/{}", item["id"]), json!(null)).await;
    }
    grace.refused("PUT", &format!("{path}/items/{}", elsewhere["id"]), json!(null), StatusCode::NOT_FOUND, "").await;

    // Two stories that aren't cancelled, and the task. The epic itself isn't counted.
    let all = mo.get("/goals").await;
    assert_eq!(all["can_add"], false);
    assert_eq!(all["goals"][0]["work"]["total"], 3);
    assert_eq!(all["goals"][0]["work"]["done"], 1);
    assert_eq!(all["goals"][0]["work"]["due_date"], "2027-03-01");
    let seen = grace.get(&path).await;
    assert_eq!(seen["items"].as_array().unwrap().len(), 1);
    assert_eq!(seen["items"][0]["title"], "Help pages");
    assert_eq!(seen["hidden"], 1);
    assert_eq!(ada.get(&path).await["hidden"], 0);

    let measure = seen["measures"][0].clone();
    assert_eq!(measure["current"], 40.0);
    let reading = format!("/goal-measures/{}", measure["id"]);
    mo.refused("PUT", &reading, json!({ "current": 30 }), StatusCode::FORBIDDEN, "owner").await;
    grace.call("PUT", &reading, json!({ "current": 25 })).await;

    // Saving keeps the measures that are sent, and deletes the rest.
    let mut changed = new;
    changed["status"] = json!("met");
    changed["measures"] = json!([{ "name": "Happy customers", "start": 1, "target": 5, "unit": "of 5" }]);
    grace.call("PUT", &path, changed.clone()).await;
    let after = grace.get(&path).await;
    assert_eq!(after["status"], "met");
    assert_eq!(after["measures"][0]["name"], "Happy customers");
    changed["measures"][0]["target"] = json!(1);
    grace.refused("PUT", &path, changed, StatusCode::UNPROCESSABLE_ENTITY, "nothing to measure").await;

    let item = ada.get("/items/by-key/WEB-1").await;
    assert_eq!(item["goals"][0]["name"], "Fewer support calls");
    grace.call("DELETE", &format!("{path}/items/{}", epic["id"]), json!(null)).await;
    mo.refused("DELETE", &path, json!(null), StatusCode::FORBIDDEN, "owner").await;
    grace.call("DELETE", &path, json!(null)).await;
    assert_eq!(ada.get("/goals").await["goals"], json!([]));
}
