//! Saving work as CSV files, and bringing it in from files that other tools make.

mod common;

use axum::http::StatusCode;
use common::{Person, Server};
use serde_json::{Value, json};

/// Downloads a file and returns its text.
async fn file(person: &Person<'_>, server: &Server, method: &str, path: &str, body: Value) -> String {
    let (status, _, file) = server.request(method, path, &person.cookie, body.to_string().into_bytes()).await;
    assert_eq!(status, StatusCode::OK, "{path}");
    String::from_utf8(file).unwrap()
}

/// Asks what a file would become, then imports it with the same choices.
async fn import(person: &Person<'_>, project: &Value, mut body: Value) -> Value {
    let path = format!("/projects/{}/import", project["id"]);
    body["is_preview"] = json!(true);
    let preview = person.call("POST", &path, body.clone()).await;
    body["is_preview"] = json!(false);
    let result = person.call("POST", &path, body).await;
    assert_eq!(result["created"], preview["count"]);
    preview
}

fn problems(preview: &Value) -> Vec<String> {
    let problems = preview["problems"].as_array().unwrap();
    problems.iter().map(|problem| format!("{}: {}", problem["row"], problem["text"].as_str().unwrap())).collect()
}

#[tokio::test]
async fn work_exported_from_one_project_imports_into_another() {
    let server = Server::new();
    let ada = server.set_up().await;
    let first = ada.project("WEB").await;
    let grace = ada.add_person("Grace", &first, "member").await;
    let helper = ada.get("/me").await["id"].clone();
    ada.add_person("Vera", &first, "viewer").await;
    let label = ada
        .call("POST", &format!("/projects/{}/labels", first["id"]), json!({ "name": "A, B", "colour": "#2f6fc4" }))
        .await;
    let other = ada
        .call("POST", &format!("/projects/{}/labels", first["id"]), json!({ "name": "Power", "colour": "#2f6fc4" }))
        .await;
    let sprint = ada.call("POST", &format!("/projects/{}/sprints", first["id"]), json!({ "name": "Sprint 1" })).await;
    let states = ada.get("/projects/WEB").await["states"].clone();
    let epic = ada.item(&first, json!({ "title": "=Server room", "type": "epic" })).await;
    let full = json!({
        "title": "Fit \"both\" racks, then é", "type": "bug", "description": "- one\n- two", "priority": "urgent",
        "points": 2.5, "hours": 7, "start_date": "2027-03-01", "due_date": "2027-03-04", "parent_id": epic["id"],
        "assignee_id": grace, "helper_ids": [helper], "sprint_id": sprint["id"], "state_id": states[2]["id"], "label_ids": [label["id"], other["id"]],
    });
    let bug = ada.item(&first, full).await;
    let spent = json!({ "day": "2027-03-02", "hours": 1.5, "note": "+ travel" });
    ada.call("POST", &format!("/items/{}/time", bug["id"]), spent).await;

    // Only what was asked for, in that order. Viewers can take work out too.
    let vera = server.sign_in("vera@example.com").await;
    let path = format!("/projects/{}/items/export", first["id"]);
    let chosen = json!({ "item_ids": [bug["id"], epic["id"], 999] });
    let text = file(&vera, &server, "POST", &path, chosen.clone()).await;
    assert!(text.starts_with("\u{feff}Number,Type,Title,"), "{text}");
    assert!(text.contains(
        "WEB-2,Bug,\"Fit \"\"both\"\" racks, then é\",\"'- one\n- two\",In progress,Grace,Ada,Urgent,Sprint 1,"
    ));
    assert!(text.find("WEB-2,").unwrap() < text.find("WEB-1,Epic,'=Server room").unwrap());
    let time = file(&vera, &server, "POST", &format!("/projects/{}/time/export", first["id"]), chosen).await;
    assert!(time.contains("2027-03-02,Ada,1.5,'+ travel,WEB-2,"), "{time}");

    // The other project knows the column names, but not Grace, the sprint or the labels.
    let second = ada.project("NEW").await;
    let choices = json!({ "sprint_id": { "sprint 1": "new" } });
    let preview = import(&ada, &second, json!({ "text": text, "choices": choices })).await;
    assert_eq!(problems(&preview), Vec::<String>::new());
    assert_eq!((&preview["new_sprint_count"], &preview["already_here"]), (&json!(1), &json!(0)));
    let item = ada.get("/items/by-key/NEW-1").await;
    for field in ["title", "type", "description", "priority", "points", "hours", "start_date", "due_date"] {
        assert_eq!(item[field], bug[field], "{field}");
    }
    let parent = ada.get("/items/by-key/NEW-2").await;
    assert_eq!((&parent["title"], &parent["id"]), (&json!("=Server room"), &item["parent_id"]));
    let project = ada.get("/projects/NEW").await;
    assert_eq!(item["sprint_id"], project["sprints"][0]["id"]);
    assert_eq!((&item["state_id"], &item["assignee_id"]), (&project["states"][2]["id"], &json!(null)));
    assert_eq!((&project["labels"][0]["name"], &project["labels"][1]["name"]), (&json!("A, B"), &json!("Power")));
    assert_eq!(item["label_ids"].as_array().unwrap().len(), 2);
    assert_eq!(item["helper_ids"], json!([helper]));

    // Helpers the project doesn't have are left out, and the preview says so.
    let more = "Title,Helpers\nLift the rack,Ada; Grace";
    let preview = import(&ada, &second, json!({ "text": more })).await;
    assert_eq!(problems(&preview), ["2: Grace can't be given work in this project, so they aren't a helper."]);

    // Importing again into the first project warns that these would be copies.
    let again = ada
        .call("POST", &format!("/projects/{}/import", first["id"]), json!({ "text": text, "is_preview": true }))
        .await;
    assert_eq!((&again["already_here"], &again["matches"], &again["new_labels"]), (&json!(2), &json!([]), &json!([])));
}

#[tokio::test]
async fn estimates_export_with_rates_but_not_to_viewers() {
    let server = Server::new();
    let ada = server.set_up().await;
    let project = ada.project("WEB").await;
    ada.add_person("Vera", &project, "viewer").await;
    let skill = ada.call("POST", "/skills", json!({ "name": "Network Engineer", "hourly_rate": 5550 })).await;
    let estimate =
        ada.call("POST", &format!("/projects/{}/estimates", project["id"]), json!({ "name": "Racks/2027" })).await;
    let line =
        json!({ "phase": "Fit", "task": "Install firewall", "quantity": 3, "hours_each": 2, "skill_id": skill["id"] });
    ada.call("POST", &format!("/estimates/{}/lines", estimate["id"]), line).await;

    let vera = server.sign_in("vera@example.com").await;
    for path in
        [format!("/estimates/{}/export", estimate["id"]), format!("/projects/{}/estimates/export", project["id"])]
    {
        let text = file(&ada, &server, "GET", &path, json!(null)).await;
        assert!(text.contains("Rate (GBP)"), "{text}");
        assert!(
            text.contains("Racks/2027,Draft,Labour,Fit,Install firewall,,Network Engineer,3,2,,,6,55.5,Hour,333,,"),
            "{text}"
        );
        vera.refused("GET", &path, json!(null), StatusCode::FORBIDDEN, "").await;
    }
}

#[tokio::test]
async fn a_jira_file_keeps_its_shape() {
    let server = Server::new();
    let ada = server.set_up().await;
    let project = ada.project("WEB").await;
    let grace = ada.add_person("Grace", &project, "member").await;
    let text = "Summary,Issue key,Issue id,Issue Type,Status,Priority,Assignee,Due date,Labels,Labels,Sprint,Sprint,\
        Original estimate,Custom field (Story Points),Custom field (Epic Link),Parent id,Custom field (Rank)\n\
        Wire it,OPS-3,1003,Sub-task,Done,Highest,Grace,31/Jan/27 12:00 AM,net,power,,,5400,,,1002,x\n\
        New rack,OPS-2,1002,Story,In Review,Major,Someone Else,,net,,Sprint 4,Sprint 5,,3.0,OPS-1,,x\n\
        Server room,OPS-1,1001,Epic,To Do,Medium,,,,,,,,,,,x\n\
        Odd one,OPS-4,1004,Sub-task,Blocked,Medium,,,,,,,,,,1003,x\n";
    let preview = import(&ada, &project, json!({ "text": text, "keep_numbers": true })).await;
    assert_eq!(preview["hours_in"], "seconds");
    assert_eq!(problems(&preview), ["5: A task can't go inside a task, so it has no parent."]);
    let matched = |field: &str, value: &str| {
        let matches = preview["matches"].as_array().unwrap().iter();
        matches
            .clone()
            .find(|found| found["field"] == field && found["value"] == value)
            .map(|found| found["choice"].clone())
    };
    let states = &project["states"];
    assert_eq!(matched("state_id", "In Review"), Some(states[2]["id"].clone()));
    assert_eq!(matched("state_id", "Blocked"), Some(states[0]["id"].clone()));
    // Names that are the same need no attention.
    assert_eq!(matched("state_id", "Done"), None);
    assert_eq!(matched("assignee_id", "Someone Else"), Some(json!(null)));
    assert_eq!(matched("sprint_id", "Sprint 5"), Some(json!(null)));

    let wire = ada.get("/items/by-key/WEB-1").await;
    let rack = ada.get("/items/by-key/WEB-2").await;
    let room = ada.get("/items/by-key/WEB-3").await;
    assert_eq!((&wire["type"], &wire["priority"], &wire["hours"]), (&json!("task"), &json!("urgent"), &json!(1.5)));
    assert_eq!((&wire["assignee_id"], &wire["due_date"]), (&json!(grace), &json!("2027-01-31")));
    assert_eq!(wire["label_ids"].as_array().unwrap().len(), 2);
    assert_eq!(wire["description"], "Number before import: OPS-3");
    assert_eq!((&wire["parent_id"], &rack["parent_id"]), (&rack["id"], &room["id"]));
    assert_eq!((&rack["points"], &rack["type"]), (&json!(3.0), &json!("story")));

    // Nobody's inbox fills up, but people do follow the work they were given.
    let grace = server.sign_in("grace@example.com").await;
    assert_eq!(grace.get("/notifications/count").await["unread"].as_i64().unwrap_or(0), 0);
    assert!(!grace.get("/notifications").await.to_string().contains("Wire it"));
    assert_eq!(wire["followers"][0]["name"], "Grace");
}

#[tokio::test]
async fn an_azure_devops_file_keeps_its_shape() {
    let server = Server::new();
    let ada = server.set_up().await;
    let project = ada.project("WEB").await;
    ada.call("POST", &format!("/projects/{}/sprints", project["id"]), json!({ "name": "Sprint 1" })).await;
    let text = "\u{feff}ID,Work Item Type,Title 1,Title 2,Title 3,Assigned To,State,Priority,Tags,Iteration Path,Target Date,Description\n\
        \"165\",\"Epic\",\"Telemetry\",,,,\"New\",\"2\",,\"Web\",,\n\
        \"166\",\"Issue\",,\"Fix it\",,\"Ada <ada@example.com>\",\"Active\",\"1\",\"big job; fast\",\"Web\\Sprint 1\",\"1/31/2027 12:00:00 AM\",\"<div>Do <b>this</b></div><div>now</div>\"\n\
        \"167\",\"Task\",,,\"A step\",,\"Closed\",\"4\",,,\"2/3/2027\",\n\
        \"168\",\"Issue\",,\"Another\",,,\"To Do\",\"3\",,,,\n";
    let preview = import(&ada, &project, json!({ "text": text })).await;
    assert_eq!(problems(&preview), Vec::<String>::new());
    assert_eq!((&preview["is_day_first"], &preview["is_date_order_clear"]), (&json!(false), &json!(true)));
    assert_eq!(preview["column_names"][2], "Title 1 to 3");
    let item = async |number: u8| ada.get(&format!("/items/by-key/WEB-{number}")).await;
    let (epic, fix, step, another) = (item(1).await, item(2).await, item(3).await, item(4).await);
    assert_eq!((&fix["parent_id"], &step["parent_id"], &another["parent_id"]), (&epic["id"], &fix["id"], &epic["id"]));
    assert_eq!((&fix["priority"], &fix["description"]), (&json!("urgent"), &json!("Do this\nnow")));
    assert_eq!((&fix["due_date"], &step["due_date"]), (&json!("2027-01-31"), &json!("2027-02-03")));
    assert!(fix["assignee_id"].is_i64() && fix["sprint_id"].is_i64() && epic["sprint_id"].is_null());
    let labels = ada.get("/projects/WEB").await["labels"].clone();
    assert_eq!((&labels[0]["name"], &labels[1]["name"]), (&json!("big job"), &json!("fast")));
}

#[tokio::test]
async fn mistakes_in_a_file_are_explained() {
    let server = Server::new();
    let ada = server.set_up().await;
    let project = ada.project("WEB").await;
    ada.add_person("Vera", &project, "viewer").await;
    let text = "What;Who;When;From;Size;Inside\n\
        Order racks;nobody;03/04/2027;;lots;\n\
        ;Ada;;;;\n\
        ;;;;;\n\
        Fit racks;Ada;01/02/2027;soon;7,5;Missing\n\
        Late;;01/02/2027;02/02/2027;;\n";
    let path = format!("/projects/{}/import", project["id"]);
    let body = json!({ "text": text, "is_preview": true });
    // None of the headings are familiar, so there is nothing to import until someone says which holds the titles.
    assert_eq!(ada.call("POST", &path, body).await["count"], 0);
    let wrong = StatusCode::UNPROCESSABLE_ENTITY;
    ada.refused("POST", &path, json!({ "text": text, "is_preview": false }), wrong, "titles").await;

    let columns = json!({ "title": 0, "assignee_id": 1, "due_date": 2, "start_date": 3, "points": 4, "parent_id": 5 });
    let preview = import(&ada, &project, json!({ "text": text, "columns": columns, "is_day_first": true })).await;
    assert_eq!(preview["is_date_order_clear"], false);
    assert_eq!(
        problems(&preview),
        [
            "2: “lots” isn't a number we can use, so Points is left empty.",
            "3: There is no title, so this row is left out.",
            "5: “soon” isn't a date we recognise, so Starts is left empty.",
            "5: The parent “Missing” wasn't found, so it has none.",
            "6: It starts after it is due, so Starts is left empty.",
        ]
    );
    assert_eq!(ada.get("/items/by-key/WEB-1").await["due_date"], "2027-04-03");
    assert_eq!(ada.get("/items/by-key/WEB-2").await["points"], 7.5);

    for (text, words) in [("", "empty"), ("Title\n", "headings"), (&format!("Title\n{}", "x\n".repeat(5001)), "5000")] {
        ada.refused("POST", &path, json!({ "text": text, "is_preview": true }), wrong, words).await;
    }
    let body = json!({ "text": "Title\nx", "columns": { "title": 7 }, "is_preview": true });
    ada.refused("POST", &path, body, wrong, "columns").await;
    // A choice that doesn't belong to the project changes nothing at all.
    let body = json!({ "text": "Title,Status\none,To do\ntwo,odd", "choices": { "state_id": { "odd": 999 } }, "is_preview": false });
    ada.refused("POST", &path, body, wrong, "row 3").await;
    assert_eq!(ada.get(&format!("/projects/{}/items", project["id"])).await.as_array().unwrap().len(), 3);
    let vera = server.sign_in("vera@example.com").await;
    vera.refused("POST", &path, json!({ "text": "Title\nx", "is_preview": true }), StatusCode::FORBIDDEN, "").await;
}
