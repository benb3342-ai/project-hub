//! Several people on one work item, replies to comments, and reactions.

mod common;

use axum::http::StatusCode;
use common::Server;
use serde_json::{Value, json};

#[tokio::test(flavor = "multi_thread")]
async fn helpers_share_work_with_its_assignee() {
    let server = Server::new();
    let ada = server.set_up().await;
    let project = ada.project("WEB").await;
    let grace_id = ada.add_person("Grace", &project, "member").await;
    let alan_id = ada.add_person("Alan", &project, "member").await;
    let viewer_id = ada.add_person("Vera", &project, "viewer").await;
    let grace = server.sign_in("grace@example.com").await;
    let alan = server.sign_in("alan@example.com").await;
    let soon = chrono::Utc::now().date_naive().succ_opt().unwrap().to_string();

    let new = json!({ "title": "Lift the rack", "assignee_id": grace_id, "helper_ids": [alan_id, grace_id, alan_id], "due_date": soon });
    let item = ada.item(&project, new).await;
    // Someone it's assigned to isn't a helper as well.
    assert_eq!(item["helper_ids"], json!([alan_id]));
    let path = format!("/items/{}", item["id"]);
    assert_eq!(ada.get(&format!("/projects/{}/items", project["id"])).await[0]["helper_ids"], json!([alan_id]));
    for helpers in [json!([viewer_id]), json!([9999]), json!("Alan")] {
        let (status, _) = ada.try_call("PATCH", &path, json!({ "helper_ids": helpers })).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{helpers}");
    }

    // A helper is told, follows it, and finds it on Home.
    let news = alan.get("/notifications").await;
    assert_eq!((&news[0]["kind"], news.as_array().unwrap().len()), (&json!("assigned"), 1), "{news}");
    let home = alan.get("/home").await;
    assert_eq!((&home["assigned"][0]["key"], &home["assigned"][0]["is_helping"]), (&json!("WEB-1"), &json!(true)));
    assert_eq!(grace.get("/home").await["assigned"][0]["is_helping"], false);
    project_hub::notifications::tell_about_due_dates(&server.app.db()).unwrap();
    project_hub::notifications::tell_about_due_dates(&server.app.db()).unwrap();
    for person in [&alan, &grace] {
        let news = person.get("/notifications").await;
        assert_eq!(news.as_array().unwrap().iter().filter(|one| one["kind"] == "due").count(), 1, "{news}");
    }

    // Swapping the two needs only the assignee to change, and the history says who helped.
    ada.call("PATCH", &path, json!({ "assignee_id": alan_id })).await;
    assert_eq!(ada.get("/items/by-key/WEB-1").await["helper_ids"], json!([]));
    ada.call("PATCH", &path, json!({ "helper_ids": [grace_id] })).await;
    let item = ada.get("/items/by-key/WEB-1").await;
    let line = &item["activity"][0];
    assert_eq!((&line["field"], &line["new_value"]), (&json!("helpers"), &json!("Grace")));

    // A copy keeps its helpers. Work that moves to another project leaves behind anyone who isn't in it.
    let copy = ada.call("POST", &format!("{path}/copy"), json!({ "title": "Lift another" })).await;
    let copy = ada.get(&format!("/items/by-key/{}", copy["key"].as_str().unwrap())).await;
    assert_eq!(copy["helper_ids"], json!([grace_id]));
    let other = ada.project("OPS").await;
    ada.call("PUT", &format!("/projects/{}/members/{alan_id}", other["id"]), json!({ "role": "member" })).await;
    ada.call("POST", &format!("/items/{}/transfer", copy["id"]), json!({ "project_id": other["id"] })).await;
    let moved = ada.get("/items/by-key/OPS-1").await;
    assert_eq!((&moved["assignee_id"], &moved["helper_ids"]), (&json!(alan_id), &json!([])));

    // Leaving the project gives up helping with what isn't finished.
    ada.call("DELETE", &format!("/projects/{}/members/{grace_id}", project["id"]), json!(null)).await;
    assert_eq!(ada.get("/items/by-key/WEB-1").await["helper_ids"], json!([]));
}

fn bodies(comments: &Value) -> Vec<&str> {
    comments.as_array().unwrap().iter().map(|comment| comment["body"].as_str().unwrap()).collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn comments_have_replies_and_reactions() {
    let server = Server::new();
    let ada = server.set_up().await;
    let project = ada.project("WEB").await;
    ada.add_person("Grace", &project, "member").await;
    ada.add_person("Vera", &project, "viewer").await;
    let grace = server.sign_in("grace@example.com").await;
    let vera = server.sign_in("vera@example.com").await;
    let item = ada.item(&project, json!({ "title": "Lift the rack" })).await;
    let other = ada.item(&project, json!({ "title": "Something else" })).await;
    let path = format!("/items/{}/comments", item["id"]);
    let first = ada.call("POST", &path, json!({ "body": "Which lift?" })).await["id"].clone();
    ada.call("POST", &path, json!({ "body": "Van booked" })).await;
    let reply = grace.call("POST", &path, json!({ "body": "The goods one", "parent_id": first })).await["id"].clone();
    assert_eq!(ada.get("/notifications").await[0]["comment"], "The goods one");

    // Threads are one level deep, and stay on one work item.
    let deeper = json!({ "body": "No", "parent_id": reply });
    ada.refused("POST", &path, deeper, StatusCode::UNPROCESSABLE_ENTITY, "replied to").await;
    let elsewhere = format!("/items/{}/comments", other["id"]);
    let lost = json!({ "body": "No", "parent_id": first });
    ada.refused("POST", &elsewhere, lost, StatusCode::UNPROCESSABLE_ENTITY, "replied to").await;

    let react = format!("/comments/{first}/reactions");
    for person in [&grace, &ada, &ada] {
        person.call("POST", &react, json!({ "emoji": "👍", "is_on": true })).await;
    }
    let refused = json!({ "emoji": "🙈", "is_on": true });
    ada.refused("POST", &react, refused, StatusCode::UNPROCESSABLE_ENTITY, "Choose one of").await;
    let (status, _) = vera.try_call("POST", &react, json!({ "emoji": "👍", "is_on": true })).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let comments = grace.get("/items/by-key/WEB-1").await["comments"].clone();
    assert_eq!(
        comments[0]["reactions"],
        json!([{ "emoji": "👍", "count": 2, "names": "Grace, Ada", "is_mine": true }])
    );
    assert_eq!(comments[2]["parent_id"], first);
    grace.call("POST", &react, json!({ "emoji": "👍", "is_on": false })).await;
    let comments = grace.get("/items/by-key/WEB-1").await["comments"].clone();
    assert_eq!(comments[0]["reactions"], json!([{ "emoji": "👍", "count": 1, "names": "Ada", "is_mine": false }]));

    // Replies go to the bin with their comment, and come back with it.
    ada.call("DELETE", &format!("/comments/{first}"), json!(null)).await;
    assert_eq!(bodies(&ada.get("/items/by-key/WEB-1").await["comments"]), ["Van booked"]);
    ada.call("POST", &format!("/bin/comment/{first}/restore"), json!(null)).await;
    let item = ada.get("/items/by-key/WEB-1").await;
    assert_eq!(bodies(&item["comments"]), ["Which lift?", "Van booked", "The goods one"]);
    assert_eq!(item["comments"][0]["reactions"][0]["names"], "Ada");

    // Comments on wiki pages have reactions too.
    let page = ada.call("POST", &format!("/projects/{}/pages", project["id"]), json!({ "title": "Plan" })).await;
    let path = format!("/pages/{}", page["id"]);
    let comment = ada.call("POST", &format!("{path}/comments"), json!({ "body": "Nice" })).await;
    let react = format!("/page-comments/{}/reactions", comment["id"]);
    grace.call("POST", &react, json!({ "emoji": "🎉", "is_on": true })).await;
    assert_eq!(ada.get(&path).await["comments"][0]["reactions"][0]["names"], "Grace");
}
