//! Work that waits for other work in different ways, and across projects.

mod common;

use axum::http::StatusCode;
use common::{Person, Server};
use serde_json::{Value, json};

const WRONG: StatusCode = StatusCode::UNPROCESSABLE_ENTITY;

async fn dates(ada: &Person<'_>, item: &Value) -> String {
    let item = ada.get(&format!("/items/by-key/{}", item["key"].as_str().unwrap())).await;
    format!("{} {}", item["start_date"].as_str().unwrap_or("none"), item["due_date"].as_str().unwrap_or("none"))
}

fn wait(item: &Value, other: &Value) -> String {
    format!("/items/{}/waits-for/{}", item["id"], other["id"])
}

#[tokio::test]
async fn work_can_start_or_finish_together() {
    let server = Server::new();
    let ada = server.set_up().await;
    let project = ada.project("WEB").await;
    // 4 January 2027 is a Monday.
    let dated = async |title: &str, start: &str, due: &str| {
        ada.item(&project, json!({ "title": title, "start_date": start, "due_date": due })).await
    };
    let first = dated("First", "2027-01-04", "2027-01-08").await;
    let together = dated("Start together", "2027-01-04", "2027-01-05").await;
    let ends = dated("Finish together", "2027-01-04", "2027-01-05").await;
    let later = dated("Later", "2027-01-04", "2027-01-04").await;
    let fine = dated("Fine already", "2027-01-08", "2027-01-08").await;
    let overlap = ada.item(&project, json!({ "title": "Overlap", "hours": 7.5 })).await;
    for (item, kind, gap) in [
        (&together, "start_start", 2),
        (&ends, "finish_finish", 0),
        (&later, "finish_start", 2),
        (&fine, "finish_start", -1),
        (&overlap, "finish_start", -1),
    ] {
        ada.call("PUT", &wait(item, &first), json!({ "kind": kind, "gap": gap })).await;
    }
    ada.refused("PUT", &wait(&later, &first), json!({ "gap": 1000 }), WRONG, "250 working days").await;
    ada.refused("PUT", &wait(&first, &later), json!({ "kind": "start_start" }), WRONG, "each other").await;

    let path = format!("/projects/{}", project["id"]);
    let timeline = ada.get(&format!("{path}/timeline")).await;
    let clashes: Vec<bool> =
        timeline["dependencies"].as_array().unwrap().iter().map(|wait| wait["is_clash"] == true).collect();
    assert_eq!(clashes, [true, true, true, false, false]);

    let request = json!({ "item_ids": [overlap["id"]], "from": "2027-01-04" });
    assert_eq!(ada.call("POST", &format!("{path}/schedule"), request).await["changed"], 4);
    assert_eq!(dates(&ada, &together).await, "2027-01-06 2027-01-07");
    assert_eq!(dates(&ada, &ends).await, "2027-01-07 2027-01-08");
    assert_eq!(dates(&ada, &later).await, "2027-01-13 2027-01-13");
    assert_eq!(dates(&ada, &fine).await, "2027-01-08 2027-01-08");
    // Friday is half an hour shorter than the work needs.
    assert_eq!(dates(&ada, &overlap).await, "2027-01-08 2027-01-11");
    assert_eq!(ada.call("POST", &format!("{path}/schedule"), json!({})).await["changed"], 0);

    // The first piece decides when the last one starts, so neither has any days to spare.
    let spare = ada.get(&format!("{path}/timeline")).await["critical_path"]["spare"].clone();
    let of = |item: &Value| spare[item["id"].to_string()].as_i64();
    assert_eq!((of(&first), of(&later), of(&together)), (Some(0), Some(0), Some(4)));

    // Something that starts together is only held up until the other starts.
    let blocked = async |item: &Value| {
        let items = ada.get(&format!("{path}/items")).await;
        items.as_array().unwrap().iter().find(|other| other["id"] == item["id"]).unwrap()["is_blocked"] == true
    };
    assert_eq!((blocked(&together).await, blocked(&ends).await, blocked(&later).await), (true, false, true));
    let doing = project["states"].as_array().unwrap().iter().find(|state| state["category"] == "in_progress").unwrap();
    ada.call("PATCH", &format!("/items/{}", first["id"]), json!({ "state_id": doing["id"] })).await;
    assert_eq!((blocked(&together).await, blocked(&later).await, blocked(&overlap).await), (false, true, false));

    // A copy waits in the same way.
    let parent = ada.item(&project, json!({ "title": "Epic", "type": "epic" })).await;
    for item in [&first, &later] {
        ada.call("PATCH", &format!("/items/{}", item["id"]), json!({ "parent_id": parent["id"] })).await;
    }
    ada.call("POST", &format!("/items/{}/copy", parent["id"]), json!({ "title": "Again", "with_children": true }))
        .await;
    let waits = ada.get(&format!("{path}/timeline")).await["dependencies"].clone();
    assert_eq!(
        waits.as_array().unwrap().iter().filter(|wait| wait["gap"] == 2 && wait["kind"] == "finish_start").count(),
        2
    );
}

#[tokio::test]
async fn projects_can_wait_for_each_other() {
    let server = Server::new();
    let ada = server.set_up().await;
    let (web, ops) = (ada.project("WEB").await, ada.project("OPS").await);
    ada.add_person("Grace", &ops, "member").await;
    let grace = server.sign_in("grace@example.com").await;
    let dates_of = |start: &str, due: &str| json!({ "start_date": start, "due_date": due });
    let with = |title: &str, mut dates: Value| {
        dates["title"] = json!(title);
        dates
    };
    let survey = ada.item(&web, with("Survey", dates_of("2027-01-04", "2027-01-08"))).await;
    let racks = ada.item(&ops, with("Racks", dates_of("2027-01-06", "2027-01-07"))).await;
    grace.refused("PUT", &wait(&racks, &survey), json!(null), StatusCode::NOT_FOUND, "").await;
    ada.call("PUT", &wait(&racks, &survey), json!(null)).await;
    ada.refused("PUT", &wait(&survey, &racks), json!(null), WRONG, "each other").await;

    // Everyone's work is together for someone who can open both.
    let together = ada.get("/timeline").await;
    let keys: Vec<&str> =
        together["projects"].as_array().unwrap().iter().map(|one| one["key"].as_str().unwrap()).collect();
    assert_eq!(keys, ["OPS", "WEB"]);
    assert_eq!(together["dependencies"][0]["is_clash"], true);
    let hers = grace.get("/timeline").await;
    assert_eq!(hers["projects"].as_array().unwrap().len(), 1);
    assert_eq!(hers["dependencies"], json!([]));
    assert!(!hers.to_string().contains("Survey"));
    assert_eq!(grace.get("/items/by-key/OPS-1").await["waits_for"], json!([]));

    // Only the project that someone asks about moves.
    assert_eq!(grace.call("POST", &format!("/projects/{}/schedule", ops["id"]), json!({})).await["changed"], 1);
    assert_eq!(dates(&ada, &racks).await, "2027-01-11 2027-01-12");
    assert_eq!(dates(&ada, &survey).await, "2027-01-04 2027-01-08");
    let plan = ada.get(&format!("/projects/{}/timeline", ops["id"])).await["critical_path"].clone();
    assert_eq!(plan["spare"].as_object().unwrap().len(), 1);

    // Private work and archived projects aren't there.
    ada.call("PATCH", &format!("/items/{}", racks["id"]), json!({ "is_private": true })).await;
    assert!(!grace.get("/timeline").await.to_string().contains("Racks"));
    ada.call("PUT", &format!("/projects/{}/archive", web["id"]), json!({ "is_archived": true })).await;
    assert!(!ada.get("/timeline").await.to_string().contains("Survey"));
}
