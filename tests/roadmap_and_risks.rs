//! Initiatives that span projects, the risk register, and ROAM boards.

mod common;

use axum::http::StatusCode;
use common::Server;
use serde_json::{Value, json};

const WRONG: StatusCode = StatusCode::UNPROCESSABLE_ENTITY;

#[tokio::test]
async fn initiatives_add_up_epics_from_several_projects() {
    let server = Server::new();
    let ada = server.set_up().await;
    let (web, ops) = (ada.project("WEB").await, ada.project("OPS").await);
    ada.add_person("Grace", &web, "member").await;
    ada.add_person("Mo", &web, "viewer").await;
    let (grace, mo) = (server.sign_in("grace@example.com").await, server.sign_in("mo@example.com").await);
    let done = web["states"].as_array().unwrap().iter().find(|state| state["name"] == "Done").unwrap()["id"].clone();

    let site = ada.item(&web, json!({ "title": "New site", "type": "epic" })).await;
    let dates = json!({ "title": "Design", "type": "story", "parent_id": site["id"], "state_id": done,
        "start_date": "2027-02-01", "due_date": "2027-02-10" });
    let story = ada.item(&web, dates).await;
    ada.item(&web, json!({ "title": "Build", "type": "story", "parent_id": site["id"], "due_date": "2027-04-20" }))
        .await;
    let move_out = ada.item(&ops, json!({ "title": "Move out", "type": "epic", "due_date": "2027-09-30" })).await;

    mo.refused("POST", "/initiatives", json!({ "name": "X" }), StatusCode::FORBIDDEN, "change work").await;
    let id = grace.call("POST", "/initiatives", json!({ "name": "New office" })).await["id"].clone();
    let place = |item: &Value| format!("/items/{}/initiative", item["id"]);
    let here = json!({ "initiative_id": id });
    grace.call("PUT", &place(&site), here.clone()).await;
    ada.call("PUT", &place(&move_out), here.clone()).await;
    mo.refused("PUT", &place(&site), here.clone(), StatusCode::FORBIDDEN, "member").await;
    grace.refused("PUT", &place(&move_out), here.clone(), StatusCode::NOT_FOUND, "").await;
    grace.refused("PUT", &place(&story), here, WRONG, "Only epics").await;

    // Grace can't open Operations, but is told how the whole initiative is going.
    let seen = grace.get("/roadmap").await;
    assert_eq!(seen["initiatives"][0]["work"]["total"], 3);
    assert_eq!(seen["initiatives"][0]["work"]["done"], 1);
    assert_eq!(seen["initiatives"][0]["work"]["start_date"], "2027-02-01");
    assert_eq!(seen["initiatives"][0]["work"]["due_date"], "2027-09-30");
    assert_eq!(seen["epics"].as_array().unwrap().len(), 1);
    assert_eq!(seen["epics"][0]["work"]["due_date"], "2027-04-20");
    assert_eq!(seen["epics"][0]["initiative_id"], id);
    assert_eq!(ada.get("/roadmap").await["epics"].as_array().unwrap().len(), 2);

    let path = format!("/initiatives/{id}");
    let wrong = json!({ "name": "New office", "start_date": "2027-05-01", "end_date": "2027-04-01" });
    grace.refused("PUT", &path, wrong, WRONG, "before").await;
    grace.call("PUT", &path, json!({ "name": "Leeds office", "start_date": "2027-01-10" })).await;
    assert_eq!(ada.get("/roadmap").await["initiatives"][0]["name"], "Leeds office");
    mo.refused("DELETE", &path, json!(null), StatusCode::FORBIDDEN, "owner").await;
    grace.call("DELETE", &path, json!(null)).await;
    let left = ada.get("/roadmap").await;
    assert_eq!(left["initiatives"], json!([]));
    assert_eq!(left["epics"][0]["initiative_id"], json!(null));
}

#[tokio::test]
async fn risks_are_scored_and_sorted() {
    let server = Server::new();
    let ada = server.set_up().await;
    let (web, ops) = (ada.project("WEB").await, ada.project("OPS").await);
    ada.add_person("Mo", &web, "viewer").await;
    let mo = server.sign_in("mo@example.com").await;
    let risks = format!("/projects/{}/risks", web["id"]);

    ada.call("POST", &risks, json!({ "title": "Late delivery", "likelihood": 2, "impact": 3 })).await;
    let worst = json!({ "title": "=Power cut", "likelihood": 4, "impact": 5, "owner_id": 1, "response": "reduce" });
    let worst = ada.call("POST", &risks, worst).await["id"].clone();
    for (fields, why) in [
        (json!({}), "can't be empty"),
        (json!({ "title": "X", "likelihood": 6 }), "1 to 5"),
        (json!({ "title": "X", "owner_id": 99 }), "in this project"),
        (json!({ "title": "X", "score": 1 }), "no field"),
    ] {
        ada.refused("POST", &risks, fields, WRONG, why).await;
    }
    mo.refused("POST", &risks, json!({ "title": "X" }), StatusCode::FORBIDDEN, "member").await;

    let work = ada.item(&web, json!({ "title": "Fit a battery" })).await;
    let elsewhere = ada.item(&ops, json!({ "title": "Other" })).await;
    let one = format!("/risks/{worst}");
    ada.call("PUT", &format!("{one}/items/{}", work["id"]), json!(null)).await;
    ada.refused("PUT", &format!("{one}/items/{}", elsewhere["id"]), json!(null), WRONG, "same project").await;

    let list = mo.get(&risks).await;
    assert_eq!(list[0]["title"], "=Power cut");
    assert_eq!(list[0]["score"], 20);
    assert_eq!(list[0]["items"][0]["title"], "Fit a battery");
    assert_eq!(list[1]["score"], 6);
    assert_eq!(ada.get("/items/by-key/WEB-1").await["risks"][0]["score"], 20);

    // A title can't run as a formula in Excel.
    let (status, _, file) = server.request("GET", &format!("{risks}/export"), &mo.cookie, Vec::new()).await;
    assert_eq!(status, StatusCode::OK);
    assert!(String::from_utf8(file).unwrap().contains("'=Power cut,,4,5,20,Ada,reduce"));

    ada.call("PATCH", &one, json!({ "status": "closed", "review_date": "2027-03-01" })).await;
    assert_eq!(ada.get(&risks).await[1]["review_date"], "2027-03-01");
    ada.call("DELETE", &one, json!(null)).await;
    assert_eq!(ada.get(&risks).await.as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn resolving_on_the_roam_board_closes_a_risk() {
    let server = Server::new();
    let ada = server.set_up().await;
    let (web, ops) = (ada.project("WEB").await, ada.project("OPS").await);
    let interval = |project: &Value| format!("/projects/{}/intervals", project["id"]);
    let new = json!({ "name": "PI 1", "start_date": "2027-01-04", "sprint_count": 2, "sprint_weeks": 2 });
    let ours = ada.call("POST", &interval(&web), new.clone()).await["id"].clone();
    let theirs = ada.call("POST", &interval(&ops), new).await["id"].clone();
    let risks = format!("/projects/{}/risks", web["id"]);
    ada.refused("POST", &risks, json!({ "title": "X", "interval_id": theirs }), WRONG, "isn't in this project").await;
    let id = ada.call("POST", &risks, json!({ "title": "No test kit", "interval_id": ours })).await["id"].clone();
    let one = format!("/risks/{id}");

    for (change, status, roam) in [
        (json!({ "roam": "owned" }), "open", json!("owned")),
        (json!({ "status": "happened" }), "happened", json!("owned")),
        (json!({ "roam": "mitigated" }), "happened", json!("mitigated")),
        (json!({ "roam": "resolved" }), "closed", json!("resolved")),
        (json!({ "roam": null }), "open", json!(null)),
    ] {
        ada.call("PATCH", &one, change).await;
        let risk = ada.get(&risks).await[0].clone();
        assert_eq!(risk["status"], status);
        assert_eq!(risk["roam"], roam);
    }
    // The risk outlives the interval.
    ada.call("DELETE", &format!("/intervals/{ours}"), json!(null)).await;
    assert_eq!(ada.get(&risks).await[0]["interval_id"], json!(null));
}
