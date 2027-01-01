//! A project's own types of work and its own fields.

mod common;

use axum::http::StatusCode;
use common::{Person, Server};
use serde_json::{Value, json};

const WRONG: StatusCode = StatusCode::UNPROCESSABLE_ENTITY;

async fn add_type(person: &Person<'_>, project: &Value, name: &str, base: &str) -> Value {
    let body = json!({ "name": name, "base": base, "icon": "warning", "colour": "red" });
    person.call("POST", &format!("/projects/{}/types", project["id"]), body).await["id"].clone()
}

async fn add_field(person: &Person<'_>, project: &Value, body: Value) -> String {
    person.call("POST", &format!("/projects/{}/fields", project["id"]), body).await["id"].to_string()
}

fn history(item: &Value) -> Vec<String> {
    let lines = item["activity"].as_array().unwrap().iter();
    lines.map(|line| format!("{}: {} > {}", line["field"], line["old_value"], line["new_value"])).collect()
}

#[tokio::test]
async fn work_can_have_a_type_of_the_projects_own() {
    let server = Server::new();
    let ada = server.set_up().await;
    let project = ada.project("WEB").await;
    let other = ada.project("HR").await;
    ada.add_person("Grace", &project, "member").await;
    let risk = add_type(&ada, &project, "Risk", "story").await;
    let visit = add_type(&ada, &project, "Site visit", "task").await;
    let elsewhere = add_type(&ada, &other, "Risk", "story").await;

    let item = ada.item(&project, json!({ "title": "Flood", "work_type_id": risk })).await;
    assert_eq!((&item["type"], &item["work_type_id"]), (&json!("story"), &risk));
    let path = format!("/items/{}", item["id"]);

    // Levels work as they do for the built-in types, and messages use the names people know.
    let inside = ada.item(&project, json!({ "title": "Look", "work_type_id": visit, "parent_id": item["id"] })).await;
    ada.refused("PATCH", &path, json!({ "work_type_id": visit }), WRONG, "holds a Site visit").await;
    let wrong_way = json!({ "title": "Fire", "work_type_id": risk, "parent_id": inside["id"] });
    let items = format!("/projects/{}/items", project["id"]);
    ada.refused("POST", &items, wrong_way, WRONG, "A Risk can't go inside a Site visit").await;
    ada.refused("PATCH", &path, json!({ "work_type_id": elsewhere }), WRONG, "isn't available").await;

    // Choosing a built-in type clears the project's own, and the history has one line for each change.
    let bug = ada.call("PATCH", &path, json!({ "type": "bug" })).await;
    assert_eq!((&bug["type"], &bug["work_type_id"]), (&json!("bug"), &json!(null)));
    let again = ada.call("PATCH", &path, json!({ "type": "bug", "work_type_id": risk })).await;
    assert_eq!(again["type"], "story");
    assert_eq!(history(&again)[..2], ["\"type\": \"bug\" > \"Risk\"", "\"type\": \"Risk\" > \"bug\""]);

    // Lists that cover every project say how to draw it.
    ada.call("PATCH", &path, json!({ "assignee_id": ada.get("/me").await["id"] })).await;
    assert_eq!(ada.get("/home").await["assigned"][0]["type_name"], "Risk");
    assert_eq!(ada.get("/search?q=flood").await["items"][0]["type_icon"], "warning");

    // Only admins change types, names can't clash, and a level can't change under existing work.
    let grace = server.sign_in("grace@example.com").await;
    let types = format!("/projects/{}/types", project["id"]);
    let body = |name: &str| json!({ "name": name, "base": "story", "icon": "pin", "colour": "blue" });
    grace.refused("POST", &types, body("Change"), StatusCode::FORBIDDEN, "").await;
    ada.refused("POST", &types, body("Bug"), StatusCode::CONFLICT, "built-in").await;
    ada.refused("POST", &types, body("RISK"), StatusCode::CONFLICT, "in use").await;
    ada.refused("PATCH", &format!("/types/{risk}"), json!({ "base": "epic" }), StatusCode::CONFLICT, "level").await;
    ada.refused("PATCH", &format!("/types/{risk}"), json!({ "icon": "<svg>" }), WRONG, "icon").await;
    ada.call("PATCH", &format!("/types/{risk}"), json!({ "name": "Hazard", "base": "story" })).await;

    // Deleting a type leaves the work, and a field shown on it moves to the type it becomes.
    let field = json!({ "name": "Impact", "kind": "text", "shown_on": [risk.to_string()] });
    add_field(&ada, &project, field).await;
    ada.call("DELETE", &format!("/types/{risk}"), json!(null)).await;
    let item = ada.get("/items/by-key/WEB-1").await;
    assert_eq!((&item["type"], &item["work_type_id"]), (&json!("story"), &json!(null)));
    assert_eq!(ada.get("/projects/WEB").await["fields"][0]["shown_on"], json!(["story"]));
}

#[tokio::test]
async fn work_can_have_fields_of_the_projects_own() {
    let server = Server::new();
    let ada = server.set_up().await;
    let project = ada.project("WEB").await;
    let other = ada.project("HR").await;
    ada.add_person("Grace", &project, "member").await;
    let asset = add_field(&ada, &project, json!({ "name": "Asset number", "kind": "text" })).await;
    let cost = add_field(&ada, &project, json!({ "name": "Cost", "kind": "number" })).await;
    let visit = add_field(&ada, &project, json!({ "name": "Visit on", "kind": "date" })).await;
    let signed = add_field(&ada, &project, json!({ "name": "Signed off", "kind": "checkbox" })).await;
    let site = json!({ "name": "Site", "kind": "choice", "options": ["Leeds", "York"] });
    let site = add_field(&ada, &project, site).await;
    let elsewhere = add_field(&ada, &other, json!({ "name": "Cost", "kind": "number" })).await;
    let options = ada.get("/projects/WEB").await["fields"][4]["options"].clone();
    let (leeds, york) = (&options[0]["id"], &options[1]["id"]);

    let values = json!({ &asset: " RACK-77 ", &cost: -2.125, &visit: "2027-02-01", &signed: true, &site: leeds });
    let item = ada.item(&project, json!({ "title": "Firewall", "field_values": values })).await;
    let wanted = json!({ &asset: "RACK-77", &cost: -2.125, &visit: "2027-02-01", &signed: 1, &site: leeds });
    assert_eq!(item["field_values"], wanted);

    // Only the fields that are named change, and each change is in the history and followers' inboxes.
    let grace = server.sign_in("grace@example.com").await;
    let path = format!("/items/{}", item["id"]);
    let changes = json!({ &site: york, &cost: null, &signed: false, &asset: "RACK-77" });
    let changed = grace.call("PATCH", &path, json!({ "field_values": changes })).await;
    assert_eq!(changed["field_values"], json!({ &asset: "RACK-77", &visit: "2027-02-01", &site: york }));
    let lines = history(&changed);
    assert_eq!(lines.len(), 4, "{lines:?}");
    assert!(lines.contains(&"\"field:Site\": \"Leeds\" > \"York\"".to_owned()), "{lines:?}");
    assert!(lines.contains(&"\"field:Cost\": \"-2.125\" > null".to_owned()), "{lines:?}");
    assert!(ada.get("/notifications").await.to_string().contains("field:Site"));

    for (field, value, words) in [
        (&asset, json!("x".repeat(501)), "at most 500"),
        (&cost, json!("12"), "must be a number"),
        (&visit, json!("soon"), "Dates must look like"),
        (&signed, json!("yes"), "ticked"),
        (&site, json!(999), "one of the choices"),
        (&elsewhere, json!(1), "isn't available"),
    ] {
        ada.refused("PATCH", &path, json!({ "field_values": { field: value } }), WRONG, words).await;
    }

    // What is in them can be found, by the list's search box and the one for everything.
    for words in ["rack-77", "york"] {
        let found = ada.get(&format!("/projects/{}/items?q={words}", project["id"])).await;
        assert_eq!(found.as_array().unwrap().len(), 1, "{words}");
        let found = ada.get(&format!("/search?q={words}")).await;
        assert!(found["items"][0]["text"].as_str().unwrap().contains("Site: York"), "{found}");
    }
    assert_eq!(ada.get("/search?q=leeds").await["items"], json!([]));

    // Several items can change together.
    let second = ada.item(&project, json!({ "title": "Switch" })).await;
    let both = json!({ "item_ids": [item["id"], second["id"]], "changes": { "field_values": { &site: leeds } } });
    ada.call("POST", &format!("/projects/{}/items/change", project["id"]), both).await;
    let first = ada.get("/items/by-key/WEB-1").await;
    assert_eq!((&first["field_values"][&site], &first["field_values"][&asset]), (leeds, &json!("RACK-77")));
    assert_eq!(ada.get("/items/by-key/WEB-2").await["field_values"], json!({ &site: leeds }));
}

#[tokio::test]
async fn fields_can_be_changed_and_deleted() {
    let server = Server::new();
    let ada = server.set_up().await;
    let project = ada.project("WEB").await;
    ada.add_person("Grace", &project, "member").await;
    let path = format!("/projects/{}/fields", project["id"]);
    let site = json!({ "name": "Site", "kind": "choice", "options": ["Leeds", "York"], "shown_on": ["bug"] });
    let site = add_field(&ada, &project, site).await;
    let cost = add_field(&ada, &project, json!({ "name": "Cost", "kind": "number" })).await;

    for (body, status, words) in [
        (json!({ "name": "priority", "kind": "text" }), StatusCode::CONFLICT, "already have a field"),
        (json!({ "name": "SITE", "kind": "text" }), StatusCode::CONFLICT, "in use"),
        (json!({ "name": "Room", "kind": "choice" }), WRONG, "at least one"),
        (json!({ "name": "Room", "kind": "choice", "options": ["A", "a"] }), StatusCode::CONFLICT, "twice"),
        (json!({ "name": "Room", "kind": "text", "shown_on": ["99"] }), WRONG, "isn't available"),
    ] {
        ada.refused("POST", &path, body, status, words).await;
    }
    let grace = server.sign_in("grace@example.com").await;
    grace.refused("DELETE", &format!("/fields/{site}"), json!(null), StatusCode::FORBIDDEN, "").await;

    ada.call("PATCH", &format!("/fields/{cost}"), json!({ "name": "Price", "position": 0 })).await;
    ada.call("POST", &format!("/fields/{site}/options"), json!({ "names": ["Hull", "Bath"] })).await;
    let fields = ada.get("/projects/WEB").await["fields"].clone();
    assert_eq!((&fields[0]["name"], &fields[1]["shown_on"]), (&json!("Price"), &json!(["bug"])));
    let option = |index: usize| fields[1]["options"][index]["id"].clone();
    ada.call("PATCH", &format!("/field-options/{}", option(0)), json!({ "name": "Leeds North" })).await;

    // Deleting a choice empties the field where it was chosen. Deleting a field takes its filters with it.
    let hull = ada.item(&project, json!({ "title": "A", "field_values": { &site: option(2), &cost: 5 } })).await;
    let leeds = ada.item(&project, json!({ "title": "B", "field_values": { &site: option(0) } })).await;
    ada.call("DELETE", &format!("/field-options/{}", option(2)), json!(null)).await;
    assert_eq!(ada.get("/items/by-key/WEB-1").await["field_values"], json!({ &cost: 5.0 }));
    assert_eq!(ada.get("/items/by-key/WEB-2").await["field_values"], leeds["field_values"]);
    let rule = |field: &str| json!({ "field": field, "is_not": false, "values": ["none"] });
    let filters = json!({ "text": "", "rules": [rule("label"), rule(&format!("field:{site}"))] });
    let views = format!("/projects/{}/views", project["id"]);
    ada.call("POST", &views, json!({ "name": "No site", "filters": filters })).await;
    let odd = json!({ "name": "Odd", "filters": { "text": "", "rules": [rule("field:x")] } });
    ada.refused("POST", &views, odd, WRONG, "filters").await;
    ada.call("DELETE", &format!("/fields/{site}"), json!(null)).await;
    let latest = ada.get("/projects/WEB").await;
    assert_eq!(latest["views"][0]["filters"]["rules"], json!([rule("label")]));
    assert_eq!(latest["fields"].as_array().unwrap().len(), 1);
    assert_eq!(ada.get("/items/by-key/WEB-2").await["field_values"], json!({}));

    // Work in the bin keeps what was in its fields.
    ada.call("DELETE", &format!("/items/{}", hull["id"]), json!(null)).await;
    ada.call("POST", &format!("/bin/item/{}/restore", hull["id"]), json!(null)).await;
    assert_eq!(ada.get("/items/by-key/WEB-1").await["field_values"], json!({ &cost: 5.0 }));
}

#[tokio::test]
async fn own_fields_and_types_go_through_a_spreadsheet() {
    let server = Server::new();
    let ada = server.set_up().await;
    let mut projects = Vec::new();
    for key in ["WEB", "NEW"] {
        let project = ada.project(key).await;
        add_type(&ada, &project, "Écart", "story").await;
        add_type(&ada, &project, "Site visit", "task").await;
        for (name, kind) in [("Owner", "text"), ("Cost", "number"), ("Visit on", "date"), ("Signed off", "checkbox")] {
            add_field(&ada, &project, json!({ "name": name, "kind": kind })).await;
        }
        let site = json!({ "name": "Site", "kind": "choice", "options": ["Leeds", "York"] });
        add_field(&ada, &project, site).await;
        projects.push(ada.get(&format!("/projects/{key}")).await);
    }
    let id = |project: &Value, list: &str, index: usize| project[list][index]["id"].clone();
    let values = |project: &Value| {
        let field = |index: usize| id(project, "fields", index).to_string();
        let york = &project["fields"][4]["options"][1]["id"];
        json!({ field(0): "Facilities", field(1): 0.125, field(2): "2027-02-13", field(3): 1, field(4): york })
    };
    let (first, second) = (&projects[0], &projects[1]);
    let mut given = values(first);
    given[id(first, "fields", 3).to_string()] = json!(true);
    let gap = json!({ "title": "Gap", "work_type_id": id(first, "types", 1), "field_values": given });
    // Names sort by their letters' codes, so the accented one is last.
    assert_eq!(first["types"][1]["name"], "Écart");
    let gap = ada.item(first, gap).await;
    let visit = json!({ "title": "Look", "work_type_id": id(first, "types", 0), "parent_id": gap["id"] });
    let visit = ada.item(first, visit).await;

    let chosen = json!({ "item_ids": [gap["id"], visit["id"]] }).to_string().into_bytes();
    let path = format!("/projects/{}/items/export", first["id"]);
    let (_, _, file) = server.request("POST", &path, &ada.cookie, chosen).await;
    let text = String::from_utf8(file).unwrap();
    assert!(text.contains(",Owner,Cost,Visit on,Signed off,Site\r\n"), "{text}");
    assert!(text.contains(",Facilities,0.125,2027-02-13,Yes,York\r\n") && text.contains("WEB-1,Écart,"), "{text}");

    let path = format!("/projects/{}/import", second["id"]);
    let preview = ada.call("POST", &path, json!({ "text": text, "is_preview": true })).await;
    assert_eq!((&preview["problems"], &preview["matches"]), (&json!([]), &json!([])), "{preview}");
    assert_eq!(preview["sample"][0]["work_type_id"], id(second, "types", 1));
    ada.call("POST", &path, json!({ "text": text, "is_preview": false })).await;
    let item = ada.get("/items/by-key/NEW-1").await;
    assert_eq!((&item["work_type_id"], &item["field_values"]), (&id(second, "types", 1), &values(second)));
    let inside = ada.get("/items/by-key/NEW-2").await;
    assert_eq!((&inside["type"], &inside["parent_id"]), (&json!("task"), &item["id"]));

    // What can't be used is explained, and a choice we don't have can be matched to one we do.
    let odd = "Title,Type,Cost,Visit on,Signed off,Custom field (Site)\n\
        One,Écart,lots,someday,perhaps,Yorks\nTwo,Site visit,\"1,500\",13/02/2027,no,leeds\n";
    let preview = ada.call("POST", &path, json!({ "text": odd, "is_preview": true })).await;
    assert_eq!(preview["problem_count"], 3, "{preview}");
    let code = format!("field:{}", id(second, "fields", 4));
    assert_eq!((&preview["matches"][0]["field"], &preview["matches"][0]["choice"]), (&json!(code), &json!(null)));
    let york = &second["fields"][4]["options"][1]["id"];
    let choices = json!({ code: { "yorks": york } });
    ada.call("POST", &path, json!({ "text": odd, "is_preview": false, "choices": choices })).await;
    let one = ada.get("/items/by-key/NEW-3").await;
    assert_eq!(one["field_values"], json!({ id(second, "fields", 4).to_string(): york }));
    let two = ada.get("/items/by-key/NEW-4").await;
    assert_eq!(two["field_values"][id(second, "fields", 1).to_string()], 1500.0);
    assert_eq!(two["field_values"][id(second, "fields", 2).to_string()], "2027-02-13");
}
