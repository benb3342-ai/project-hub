//! Starting projects from templates, and asking a project for work.

mod common;

use axum::http::StatusCode;
use common::{Person, Server};
use serde_json::{Value, json};

const WRONG: StatusCode = StatusCode::UNPROCESSABLE_ENTITY;

async fn new_project(person: &Person<'_>, key: &str, template: &Value, starts_on: &str) -> Value {
    let new = json!({ "name": key, "key": key, "template": template, "starts_on": starts_on });
    person.call("POST", "/projects", new).await;
    person.get(&format!("/projects/{key}")).await
}

fn names(list: &Value) -> Vec<&str> {
    list.as_array().unwrap().iter().map(|one| one["name"].as_str().unwrap()).collect()
}

fn named<'a>(list: &'a Value, name: &str) -> &'a Value {
    let found = list.as_array().unwrap().iter().find(|one| one["name"] == name || one["title"] == name);
    found.unwrap_or_else(|| panic!("no {name} in {list}"))
}

#[tokio::test]
async fn ready_made_templates_all_work() {
    let server = Server::new();
    let ada = server.set_up().await;
    let templates = ada.get("/project-templates").await;
    assert_eq!(names(&templates), ["Software team", "Installation on site", "Simple list"]);
    for (index, template) in templates.as_array().unwrap().iter().enumerate() {
        let project = new_project(&ada, &format!("P{index}"), &template["id"], "2027-03-01").await;
        assert_eq!(json!(names(&project["states"])), template["columns"]);
        let items = ada.get(&format!("/projects/{}/items", project["id"])).await;
        let pages = ada.get(&format!("/projects/{}/pages", project["id"])).await;
        assert_eq!(json!(items.as_array().unwrap().len()), template["work"]);
        assert_eq!(json!(pages.as_array().unwrap().len()), template["pages"]);
    }

    // The installation has dates, counted from the day it starts.
    let project = ada.get("/projects/P1").await;
    assert_eq!(named(&project["milestones"], "Handed over")["date"], "2027-04-26");
    let items = ada.get(&format!("/projects/{}/items", project["id"])).await;
    let (epic, survey) = (named(&items, "Survey and design"), named(&items, "Survey the site"));
    assert_eq!((&survey["parent_id"], &survey["start_date"]), (&epic["id"], &json!("2027-03-01")));
    assert_eq!((&survey["work_type_id"], &survey["checks"]), (&project["types"][0]["id"], &json!(3)));
    assert_eq!(named(&items, "Write the design")["is_blocked"], true);

    // The software team's rules work straight away.
    let project = ada.get("/projects/P0").await;
    let story = ada.item(&project, json!({ "title": "Sign in" })).await;
    let task = ada.item(&project, json!({ "title": "Build", "type": "task", "parent_id": story["id"] })).await;
    let done = named(&project["states"], "Done")["id"].clone();
    ada.call("PATCH", &format!("/items/{}", task["id"]), json!({ "state_id": done })).await;
    let items = ada.get(&format!("/projects/{}/items", project["id"])).await;
    assert_eq!(named(&items, "Sign in")["state_id"], done);
    let bad = json!({ "name": "X", "key": "XX", "template": "nothing" });
    ada.refused("POST", "/projects", bad, StatusCode::NOT_FOUND, "template").await;
}

#[tokio::test]
async fn a_project_can_be_saved_as_a_template() {
    let server = Server::new();
    let ada = server.set_up().await;
    let project = ada.project("WEB").await;
    let id = &project["id"];
    let grace = ada.add_person("Grace", &project, "member").await;
    let add =
        async |what: &str, body: Value| ada.call("POST", &format!("/projects/{id}/{what}"), body).await["id"].clone();
    let (doing, done) =
        (named(&project["states"], "In progress")["id"].clone(), named(&project["states"], "Done")["id"].clone());
    let label = add("labels", json!({ "name": "Urgent", "colour": "#ff0000" })).await;
    let visit = add("types", json!({ "name": "Visit", "base": "task", "icon": "pin", "colour": "teal" })).await;
    let region =
        json!({ "name": "Region", "kind": "choice", "options": ["North", "South"], "shown_on": [visit.to_string()] });
    let region = add("fields", region).await;
    let signed = add("fields", json!({ "name": "Signed", "kind": "checkbox" })).await;
    let fields = ada.get("/projects/WEB").await["fields"].clone();
    let south = named(&named(&fields, "Region")["options"], "South")["id"].clone();
    let limits = json!({ "comes_from": [doing], "movers": [grace], "needs": [format!("field:{region}"), "assignee"] });
    ada.call("PATCH", &format!("/states/{done}"), limits).await;
    let rule = json!({ "name": "Label", "event": "moved", "state_id": doing, "type": visit.to_string(),
                       "changes": { "label_id": label, "assignee_id": grace } });
    add("rules", rule).await;
    add("rules", json!({ "name": "Gone", "event": "created", "changes": { "assignee_id": grace } })).await;
    let details = json!({ "title": "Visit", "work_type_id": visit, "assignee_id": grace, "label_ids": [label],
                          "field_values": { region.to_string(): south } });
    add("templates", json!({ "name": "A visit", "details": details })).await;
    add("page-templates", json!({ "name": "Notes", "body": "## Notes" })).await;
    let milestone = add("milestones", json!({ "name": "Opening", "date": "2026-02-10" })).await;
    let parent =
        add("pages", json!({ "title": "Guide", "body": "See ![the plan](/api/attachments/7/picture) here" })).await;
    add("pages", json!({ "title": "Chapter", "parent_id": parent })).await;

    let epic = ada.item(&project, json!({ "title": "Open the shop", "type": "epic", "milestone_id": milestone })).await;
    let one = json!({ "title": "Go there", "work_type_id": visit, "parent_id": epic["id"], "label_ids": [label],
        "start_date": "2026-02-02", "due_date": "2026-02-03", "checklist": ["Pack"], "state_id": doing, "hours": 3,
        "field_values": { region.to_string(): south, signed.to_string(): true } });
    let one = ada.item(&project, one).await;
    let two = ada.item(&project, json!({ "title": "Come back", "type": "task" })).await;
    ada.call("PUT", &format!("/items/{}/waits-for/{}", two["id"], one["id"]), json!(null)).await;
    let cancelled = named(&project["states"], "Cancelled")["id"].clone();
    ada.item(&project, json!({ "title": "Never mind", "state_id": cancelled })).await;

    let save = format!("/projects/{id}/save-as-template");
    let new = json!({ "name": "Shop", "description": "Opens a shop", "with_work": true, "with_pages": true });
    let template = ada.call("POST", &save, new.clone()).await["id"].clone();
    ada.refused("POST", &save, new.clone(), StatusCode::CONFLICT, "already in use").await;
    let taken = json!({ "name": "simple list", "with_work": false, "with_pages": false });
    ada.refused("POST", &save, taken, StatusCode::CONFLICT, "already in use").await;
    let person = server.sign_in("grace@example.com").await;
    person.refused("POST", &save, new, StatusCode::FORBIDDEN, "admin").await;
    person
        .refused(
            "DELETE",
            &format!("/project-templates/{}", template.as_str().unwrap()),
            json!(null),
            StatusCode::FORBIDDEN,
            "Only",
        )
        .await;

    // Everyone can start from it, and everything in the copy belongs to the copy.
    let copy = new_project(&person, "NEW", &template, "2027-05-03").await;
    let (new_doing, new_done) = (named(&copy["states"], "In progress"), named(&copy["states"], "Done"));
    assert_eq!((&new_done["comes_from"], &new_done["movers"]), (&json!([new_doing["id"]]), &json!([])));
    let new_region = named(&copy["fields"], "Region");
    assert_ne!(new_region["id"], region);
    assert_eq!(new_done["needs"], json!([format!("field:{}", new_region["id"]), "assignee"]));
    assert_eq!(new_region["shown_on"], json!([copy["types"][0]["id"].to_string()]));
    assert_eq!(copy["milestones"][0]["date"], "2027-05-11");
    let rules = person.get(&format!("/projects/{}/rules", copy["id"])).await;
    assert_eq!(names(&rules), ["Label"]);
    assert_eq!(rules[0]["changes"], json!({ "label_id": copy["labels"][0]["id"] }));

    let items = person.get(&format!("/projects/{}/items", copy["id"])).await;
    assert_eq!(items.as_array().unwrap().len(), 3);
    let there = named(&items, "Go there");
    assert_eq!((&there["start_date"], &there["due_date"]), (&json!("2027-05-03"), &json!("2027-05-04")));
    assert_eq!((&there["state_id"], &there["hours"]), (&copy["states"][0]["id"], &json!(3.0)));
    assert_eq!(there["parent_id"], named(&items, "Open the shop")["id"]);
    let new_south = named(&new_region["options"], "South")["id"].clone();
    assert_eq!(there["field_values"][new_region["id"].to_string()], new_south);
    assert_eq!(there["field_values"].as_object().unwrap().len(), 2);
    assert_eq!(named(&items, "Come back")["is_blocked"], true);
    let used = person.get(&format!("/templates/{}", copy["templates"][0]["id"])).await;
    assert_eq!(used["details"]["field_values"], json!({ new_region["id"].to_string(): new_south }));
    assert!(used["details"].get("assignee_id").is_none());

    let pages = person.get(&format!("/projects/{}/pages", copy["id"])).await;
    assert_eq!(named(&pages, "Chapter")["parent_id"], named(&pages, "Guide")["id"]);
    let guide = person.get(&format!("/pages/{}", named(&pages, "Guide")["id"])).await;
    assert_eq!(guide["body"], "See the plan here");

    // Without its work and pages, only the settings are kept.
    let bare = json!({ "name": "Bare shop", "with_work": false, "with_pages": false });
    let bare = ada.call("POST", &save, bare).await["id"].clone();
    let copy = new_project(&ada, "BARE", &bare, "").await;
    assert_eq!(ada.get(&format!("/projects/{}/items", copy["id"])).await, json!([]));
    ada.call("DELETE", &format!("/project-templates/{}", bare.as_str().unwrap()), json!(null)).await;
    assert_eq!(ada.get("/project-templates").await.as_array().unwrap().len(), 4);
}

#[tokio::test]
async fn people_outside_a_project_can_ask_it_for_work() {
    let server = Server::new();
    let ada = server.set_up().await;
    let project = ada.project("WEB").await;
    let other = ada.project("HR").await;
    ada.add_person("Grace", &project, "member").await;
    ada.add_person("Mo", &other, "member").await;
    let (grace, mo) = (server.sign_in("grace@example.com").await, server.sign_in("mo@example.com").await);
    let stranger = Person { server: &server, cookie: String::new() };

    let path = format!("/projects/{}/request-form", project["id"]);
    assert_eq!(grace.get(&path).await, Value::Null);
    let form = |is_open: bool, is_public: bool| {
        json!({ "is_open": is_open, "is_public": is_public, "intro": "Ask away",
                "questions": [{ "text": "Which site?", "is_needed": true }, { "text": "Anything else?", "is_needed": false }] })
    };
    grace.refused("PUT", &path, form(true, false), StatusCode::FORBIDDEN, "admin").await;
    ada.call("PUT", &path, form(true, false)).await;
    let address = format!("/ask/{}", grace.get(&path).await["token"].as_str().unwrap());

    // Mo has an account but isn't in the project.
    let shown = mo.get(&address).await;
    assert_eq!((&shown["project_name"], &shown["your_name"]), (&json!("WEB"), &json!("Mo")));
    stranger.refused("GET", &address, json!(null), StatusCode::UNAUTHORIZED, "sign in").await;
    let ask = json!({ "title": "A new laptop", "details": "Mine broke.", "needed_by": "2027-06-01", "answers": ["Leeds", ""] });
    stranger.refused("POST", &address, ask.clone(), StatusCode::UNAUTHORIZED, "sign in").await;
    let unanswered = json!({ "title": "A new laptop", "answers": [" "] });
    mo.refused("POST", &address, unanswered, WRONG, "Which site?").await;
    let token = mo.call("POST", &address, ask).await["token"].as_str().unwrap().to_owned();
    assert_eq!(mo.get(&address).await["yours"][0]["status"], "waiting");

    // It waits in the queue, which only people in the project can see.
    let queue = format!("/projects/{}/requests", project["id"]);
    mo.refused("GET", &queue, json!(null), StatusCode::NOT_FOUND, "").await;
    let request = grace.get(&queue).await[0].clone();
    assert_eq!((&request["name"], &request["contact"]), (&json!("Mo"), &json!("mo@example.com")));
    assert_eq!(grace.get("/projects/WEB").await["requests_waiting"], 1);
    assert_eq!(grace.get("/home").await["requests"][0]["waiting"], 1);
    assert_eq!(mo.get("/home").await["requests"], json!([]));

    let accept = format!("/requests/{}/accept", request["id"]);
    mo.refused("POST", &accept, json!({}), StatusCode::NOT_FOUND, "").await;
    let key = grace.call("POST", &accept, json!({ "type": "task" })).await["item_key"].clone();
    grace.refused("POST", &accept, json!({}), StatusCode::CONFLICT, "already decided").await;
    let item = grace.get(&format!("/items/by-key/{}", key.as_str().unwrap())).await;
    assert_eq!(
        (&item["title"], &item["type"], &item["due_date"]),
        (&json!("A new laptop"), &json!("task"), &json!("2027-06-01"))
    );
    let description = item["description"].as_str().unwrap();
    assert!(
        description.starts_with("Mine broke.\n\n**Which site?**\n\nLeeds\n\nAsked for by Mo (mo@example.com) on "),
        "{description}"
    );

    // Whoever has the address can follow how it is going, but sees nothing else.
    let done = named(&project["states"], "Done")["id"].clone();
    grace.call("PATCH", &format!("/items/{}", item["id"]), json!({ "state_id": done })).await;
    let progress = stranger.get(&format!("/asked/{token}")).await;
    assert_eq!((&progress["status"], &progress["category"]), (&json!("accepted"), &json!("done")));

    // Once it is public, strangers can ask too, if they say who they are.
    ada.call("PUT", &path, form(true, true)).await;
    assert_eq!(stranger.get(&address).await["your_name"], Value::Null);
    let ask = |name: &str| json!({ "title": "A desk", "answers": ["York"], "name": name, "contact": "07700 900000" });
    stranger.refused("POST", &address, ask(""), WRONG, "Your name").await;
    let token = stranger.call("POST", &address, ask("Sam")).await["token"].as_str().unwrap().to_owned();
    let request = grace.get(&queue).await[0].clone();
    grace.call("POST", &format!("/requests/{}/decline", request["id"]), json!({ "reason": "No room" })).await;
    let progress = stranger.get(&format!("/asked/{token}")).await;
    assert_eq!((&progress["status"], &progress["reason"]), (&json!("declined"), &json!("No room")));
    for _ in 1..30 {
        stranger.call("POST", &address, ask("Sam")).await;
    }
    stranger.refused("POST", &address, ask("Sam"), StatusCode::TOO_MANY_REQUESTS, "try again later").await;

    // A new address, or closing the form, stops the old address working.
    ada.call("POST", &format!("{path}/address"), json!(null)).await;
    stranger.refused("GET", &address, json!(null), StatusCode::NOT_FOUND, "form").await;
    let address = format!("/ask/{}", ada.get(&path).await["token"].as_str().unwrap());
    stranger.get(&address).await;
    ada.call("PUT", &path, form(false, true)).await;
    stranger.refused("GET", &address, json!(null), StatusCode::NOT_FOUND, "form").await;
}
