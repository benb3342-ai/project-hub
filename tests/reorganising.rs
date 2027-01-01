//! Checklists, copying work, and moving it to another project.

mod common;

use axum::http::StatusCode;
use common::{Person, Server};
use serde_json::{Value, json};

const WRONG: StatusCode = StatusCode::UNPROCESSABLE_ENTITY;

async fn add(person: &Person<'_>, project: &Value, what: &str, body: Value) -> Value {
    person.call("POST", &format!("/projects/{}/{what}", project["id"]), body).await["id"].clone()
}

async fn find(person: &Person<'_>, key: &str) -> Value {
    person.get(&format!("/items/by-key/{key}")).await
}

/// The lines of a list, with a tick in front of the ones that are done.
fn lines(item: &Value, list: &str) -> Vec<String> {
    let lines = item["checklist_lines"].as_array().unwrap().iter().filter(|line| line["list"] == list);
    lines
        .map(|line| format!("{}{}", if line["is_done"] == true { "✓" } else { "" }, line["text"].as_str().unwrap()))
        .collect()
}

#[tokio::test]
async fn checklists_can_be_ticked_off() {
    let server = Server::new();
    let ada = server.set_up().await;
    let project = ada.project("WEB").await;
    ada.add_person("Vic", &project, "viewer").await;
    let item = ada
        .item(&project, json!({ "title": "Rack", "checklist": ["Unpack", " Fit "], "criteria": ["Lights on"] }))
        .await;
    assert_eq!(
        (lines(&item, "checklist"), lines(&item, "criteria")),
        (vec!["Unpack".into(), "Fit".into()], vec!["Lights on".into()])
    );
    assert_eq!(item["activity"].as_array().unwrap().len(), 1, "what new work starts with isn't a change");
    let path = format!("/items/{}", item["id"]);

    ada.call("PATCH", &path, json!({ "checklist": ["Label", "Tidy"] })).await;
    let line = |item: &Value, text: &str| {
        let lines = item["checklist_lines"].as_array().unwrap().clone();
        format!("/checklist-lines/{}", lines.iter().find(|line| line["text"] == text).unwrap()["id"])
    };
    let item = find(&ada, "WEB-1").await;
    ada.call("PATCH", &line(&item, "Fit"), json!({ "is_done": true })).await;
    ada.call("PATCH", &line(&item, "Tidy"), json!({ "position": 0, "text": "Tidy up" })).await;
    ada.call("DELETE", &line(&item, "Unpack"), json!(null)).await;
    let item = find(&ada, "WEB-1").await;
    assert_eq!(lines(&item, "checklist"), ["Tidy up", "✓Fit", "Label"]);
    let listed = ada.get(&format!("/projects/{}/items?q=tidy", project["id"])).await[0].clone();
    assert_eq!((&listed["checks"], &listed["checks_done"]), (&json!(4), &json!(1)));
    assert_eq!(ada.get("/search?q=tidy").await["items"][0]["key"], "WEB-1");

    let history: Vec<(&str, Option<&str>, Option<&str>)> = item["activity"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| (entry["field"].as_str().unwrap(), entry["old_value"].as_str(), entry["new_value"].as_str()))
        .collect();
    assert_eq!(
        history[..4],
        [
            ("checklist", Some("Unpack"), None),
            ("checklist", Some("Tidy"), Some("Tidy up")),
            ("checklist_done", None, Some("Fit")),
            ("checklist", None, Some("Label\nTidy")),
        ]
    );

    let vic = server.sign_in("vic@example.com").await;
    vic.refused("PATCH", &line(&item, "Fit"), json!({ "is_done": false }), StatusCode::FORBIDDEN, "").await;
    vic.refused("DELETE", &line(&item, "Fit"), json!(null), StatusCode::FORBIDDEN, "").await;
    ada.refused("PATCH", &path, json!({ "checklist": [" "] }), WRONG, "can't be empty").await;
    ada.refused("PATCH", &path, json!({ "checklist": vec!["x"; 198] }), WRONG, "at most 200").await;
    ada.refused("PATCH", &path, json!({ "checklist": "x" }), WRONG, "list of lines").await;

    // Templates keep lists too, and add to what someone chose.
    let details = json!({ "title": "Visit", "checklist": ["Book parking"], "criteria": ["Customer signed"] });
    let template = add(&ada, &project, "templates", json!({ "name": "Visit", "details": details })).await;
    let item =
        ada.item(&project, json!({ "template_id": template, "title": "York", "checklist": ["Take keys"] })).await;
    assert_eq!(lines(&item, "checklist"), ["Book parking", "Take keys"]);
    assert_eq!(lines(&item, "criteria"), ["Customer signed"]);
}

#[tokio::test]
async fn work_can_be_copied_with_what_is_inside_it() {
    let server = Server::new();
    let ada = server.set_up().await;
    let project = ada.project("WEB").await;
    let grace = ada.add_person("Grace", &project, "member").await;
    ada.add_person("Vic", &project, "viewer").await;
    let label = add(&ada, &project, "labels", json!({ "name": "Urgent", "colour": "#ff0000" })).await;
    let signed = add(&ada, &project, "fields", json!({ "name": "Signed", "kind": "checkbox" })).await.to_string();
    let done =
        project["states"].as_array().unwrap().iter().find(|state| state["category"] == "done").unwrap()["id"].clone();

    let epic = ada.item(&project, json!({ "title": "Office", "type": "epic" })).await;
    let story = ada.item(&project, json!({
        "title": "Rack", "parent_id": epic["id"], "state_id": done, "assignee_id": grace, "label_ids": [label], "hours": 3,
        "due_date": "2027-03-01", "field_values": { &signed: true }, "checklist": ["Fit"],
    })).await;
    let task = ada.item(&project, json!({ "title": "Cable", "type": "task", "parent_id": story["id"] })).await;
    let other = ada.item(&project, json!({ "title": "Elsewhere" })).await;
    ada.call("PUT", &format!("/items/{}/waits-for/{}", task["id"], other["id"]), json!(null)).await;
    let second = ada.item(&project, json!({ "title": "Test", "type": "task", "parent_id": story["id"] })).await;
    ada.call("PUT", &format!("/items/{}/waits-for/{}", second["id"], task["id"]), json!(null)).await;
    ada.call("PUT", &format!("/items/{}/links/causes/{}", second["id"], task["id"]), json!(null)).await;
    let line = story["checklist_lines"][0]["id"].clone();
    ada.call("PATCH", &format!("/checklist-lines/{line}"), json!({ "is_done": true })).await;
    ada.call("POST", &format!("/items/{}/comments", story["id"]), json!({ "body": "Hello" })).await;

    // A picture in the description becomes the copy's own.
    let (_, _, file) = server
        .request(
            "POST",
            &format!("/items/{}/attachments?name=a.png", story["id"]),
            &ada.cookie,
            b"\x89PNG\r\n\x1a\nx".to_vec(),
        )
        .await;
    let file = serde_json::from_slice::<Value>(&file).unwrap()["id"].clone();
    let text = format!("![a](/api/attachments/{file}/picture)");
    ada.call("PATCH", &format!("/items/{}", story["id"]), json!({ "description": text })).await;

    let copy = ada
        .call("POST", &format!("/items/{}/copy", story["id"]), json!({ "title": "Rack 2", "with_children": true }))
        .await;
    assert_eq!((&copy["key"], &copy["title"], &copy["parent_id"]), (&json!("WEB-6"), &json!("Rack 2"), &epic["id"]));
    assert_eq!((&copy["state_id"], &copy["assignee_id"]), (&project["states"][0]["id"], &json!(grace)));
    assert_eq!(
        (&copy["label_ids"], &copy["hours"], &copy["due_date"]),
        (&json!([label]), &json!(3.0), &json!("2027-03-01"))
    );
    assert_eq!((&copy["field_values"], lines(&copy, "checklist")), (&json!({ &signed: 1 }), vec!["Fit".to_owned()]));
    assert_eq!(copy["comments"], json!([]));
    assert_eq!(
        (&copy["activity"][0]["field"], &copy["activity"][0]["new_value"]),
        (&json!("created"), &json!("WEB-2 Rack"))
    );
    let copied_file = copy["attachments"][0]["id"].clone();
    assert_eq!(copy["description"], format!("![a](/api/attachments/{copied_file}/picture)"));
    ada.call("DELETE", &format!("/attachments/{file}"), json!(null)).await;
    let (status, _, _) =
        server.request("GET", &format!("/attachments/{copied_file}/picture"), &ada.cookie, vec![]).await;
    assert_eq!(status, StatusCode::OK);

    // The work inside is linked like the originals, and only to each other.
    let (cable, test) = (find(&ada, "WEB-7").await, find(&ada, "WEB-8").await);
    assert_eq!((&cable["title"], &cable["parent_id"]), (&json!("Cable"), &copy["id"]));
    assert_eq!(cable["waits_for"], json!([]));
    assert_eq!((&test["waits_for"][0]["key"], &test["links"][0]["key"]), (&json!("WEB-7"), &json!("WEB-7")));
    assert_eq!(test["links"][0]["kind"], "causes");

    let alone = ada.call("POST", &format!("/items/{}/copy", story["id"]), json!({ "title": "Alone" })).await;
    assert_eq!(alone["key"], "WEB-9");
    assert_eq!(ada.get(&format!("/projects/{}/items", project["id"])).await.as_array().unwrap().len(), 9);
    let path = format!("/items/{}/copy", story["id"]);
    ada.refused("POST", &path, json!({ "title": "" }), WRONG, "title").await;
    server
        .sign_in("vic@example.com")
        .await
        .refused("POST", &path, json!({ "title": "x" }), StatusCode::FORBIDDEN, "")
        .await;
}

#[tokio::test]
async fn work_can_move_to_another_project_and_back() {
    let server = Server::new();
    let ada = server.set_up().await;
    let web = ada.project("WEB").await;
    let ops = ada.project("OPS").await;
    let grace = ada.add_person("Grace", &web, "member").await;
    let state = |project: &Value, category: &str| {
        project["states"].as_array().unwrap().iter().find(|state| state["category"] == category).unwrap()["id"].clone()
    };
    ada.call("PATCH", &format!("/states/{}", state(&ops, "in_progress")), json!({ "name": "Doing" })).await;
    let risk = json!({ "name": "Risk", "base": "story", "icon": "warning", "colour": "red" });
    let risk = add(&ada, &web, "types", risk).await;
    let colour = "#ff0000";
    let (both, only) = (
        add(&ada, &web, "labels", json!({ "name": "Urgent", "colour": colour })).await,
        add(&ada, &web, "labels", json!({ "name": "Website", "colour": colour })).await,
    );
    let urgent = add(&ada, &ops, "labels", json!({ "name": "urgent", "colour": colour })).await;
    let choice = |options: Value| json!({ "name": "Site", "kind": "choice", "options": options });
    let site = add(&ada, &web, "fields", choice(json!(["Leeds", "York"]))).await.to_string();
    let room = add(&ada, &web, "fields", json!({ "name": "Room", "kind": "text" })).await.to_string();
    let ops_site = add(&ada, &ops, "fields", choice(json!(["Hull", "york"]))).await.to_string();
    let option = |project: Value, index: usize| project["fields"][0]["options"][index]["id"].clone();
    let (york, ops_york) = (option(ada.get("/projects/WEB").await, 1), option(ada.get("/projects/OPS").await, 1));

    let epic = ada.item(&web, json!({ "title": "Office", "type": "epic" })).await;
    let story = ada.item(&web, json!({
        "title": "Rack", "parent_id": epic["id"], "state_id": state(&web, "in_progress"), "assignee_id": grace, "work_type_id": risk,
        "label_ids": [both, only], "field_values": { &site: york, &room: "12" }, "checklist": ["Fit"],
    })).await;
    let task = ada.item(&web, json!({ "title": "Cable", "type": "task", "parent_id": story["id"] })).await;
    let other = ada.item(&web, json!({ "title": "Order parts" })).await;
    ada.call("PUT", &format!("/items/{}/waits-for/{}", story["id"], other["id"]), json!(null)).await;
    ada.call("POST", &format!("/items/{}/comments", story["id"]), json!({ "body": "Hello" })).await;
    ada.call("POST", &format!("/items/{}/time", story["id"]), json!({ "day": "2027-01-04", "hours": 2 })).await;
    let page = json!({ "title": "Plan", "body": "See WEB-2" });
    let page = add(&ada, &web, "pages", page).await;

    // Checking says what would change, and changes nothing.
    let path = format!("/items/{}/transfer", story["id"]);
    let request = |is_check: bool| json!({ "project_id": ops["id"], "with_children": true, "is_check": is_check });
    let expected = ada.call("POST", &path, request(true)).await;
    assert_eq!(find(&ada, "WEB-2").await["key"], "WEB-2");
    let changes: Vec<&str> =
        expected["changes"].as_array().unwrap().iter().map(|change| change.as_str().unwrap()).collect();
    assert_eq!(
        changes,
        [
            "It is no longer inside WEB-1 Office.",
            "The status In progress becomes Doing.",
            "The type Risk becomes story, as OPS doesn't have it.",
            "Grace is no longer assigned, as they can't change work in OPS.",
            "The label Website is left behind, as OPS doesn't have it.",
            "Room (12) is left behind, as OPS has nowhere for it.",
            "The link with WEB-4 Order parts becomes “relates to”, as work can only wait for work in its own project.",
        ]
    );
    assert_eq!(ada.call("POST", &path, request(false)).await, expected);

    // Everything that belongs to it went along, and its old number still finds it.
    let moved = find(&ada, "WEB-2").await;
    assert_eq!((&moved["key"], &moved["id"], &moved["parent_id"]), (&json!("OPS-1"), &story["id"], &json!(null)));
    assert_eq!((&moved["label_ids"], &moved["field_values"]), (&json!([urgent]), &json!({ &ops_site: ops_york })));
    assert_eq!((&moved["comments"][0]["body"], &moved["hours_spent"]), (&json!("Hello"), &json!(2.0)));
    assert_eq!((&moved["links"][0]["key"], &moved["waits_for"]), (&json!("WEB-4"), &json!([])));
    assert_eq!(
        (&moved["pages"][0]["project_key"], lines(&moved, "checklist")),
        (&json!("WEB"), vec!["Fit".to_owned()])
    );
    let latest = &moved["activity"][0];
    let created = moved["activity"].as_array().unwrap().last().unwrap();
    assert_eq!(
        (&latest["field"], &latest["old_value"], &latest["new_value"]),
        (&json!("relates_to"), &json!(null), &json!("WEB-4 Order parts"))
    );
    assert_eq!(created["field"], "created");
    assert!(
        moved["activity"]
            .as_array()
            .unwrap()
            .iter()
            .any(|entry| entry["field"] == "project" && entry["old_value"] == "WEB-2")
    );
    assert_eq!(find(&ada, "WEB-3").await["parent_id"], story["id"]);
    assert_eq!(ada.get("/search?q=web-2").await["items"][0]["key"], "OPS-1");

    // A page saved later still links to it.
    let page_path = format!("/pages/{page}");
    let body = json!({ "title": "Plan", "body": "See WEB-2 and OPS-1", "parent_id": null, "version": 1 });
    ada.call("PATCH", &page_path, body).await;
    assert_eq!(find(&ada, "OPS-1").await["pages"].as_array().unwrap().len(), 1);

    // Someone who can't open the new project can't follow the old number there, or see it among the links.
    let grace = server.sign_in("grace@example.com").await;
    grace.refused("GET", "/items/by-key/WEB-2", json!(null), StatusCode::NOT_FOUND, "").await;
    assert_eq!(find(&grace, "WEB-4").await["links"], json!([]));
    assert_eq!(find(&ada, "WEB-4").await["links"][0]["key"], "OPS-1");
    let hers = json!({ "project_id": ops["id"] });
    grace.refused("POST", &format!("/items/{}/transfer", other["id"]), hers, StatusCode::NOT_FOUND, "").await;

    // Going back without its child, it gets its old number again, and new work never takes a number that is in use.
    let back = ada.call("POST", &path, json!({ "project_id": web["id"] })).await;
    assert_eq!(
        (&back["key"], &back["changes"][0]),
        (&json!("WEB-2"), &json!("The work item inside it stays here, without a parent."))
    );
    assert_eq!(find(&ada, "OPS-1").await["key"], "WEB-2");
    let child = find(&ada, "WEB-3").await;
    assert_eq!((&child["key"], &child["id"], &child["parent_id"]), (&json!("OPS-2"), &task["id"], &json!(null)));
    assert_eq!(ada.item(&web, json!({ "title": "New" })).await["key"], "WEB-5");
    assert_eq!(ada.item(&ops, json!({ "title": "New" })).await["key"], "OPS-3");
    ada.refused("POST", &path, json!({ "project_id": web["id"] }), WRONG, "already in").await;
}
