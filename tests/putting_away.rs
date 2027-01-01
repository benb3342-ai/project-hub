//! Archiving and deleting projects, and the links on their overviews.

mod common;

use axum::http::StatusCode;
use common::Server;
use project_hub::api::bin;
use project_hub::notifications::tell_about_due_dates;
use serde_json::{Value, json};

#[tokio::test]
async fn an_archived_project_can_be_read_but_not_changed() {
    let server = Server::new();
    let ada = server.set_up().await;
    let project = ada.project("WEB").await;
    let id = &project["id"];
    let grace_id = ada.add_person("Grace", &project, "member").await;
    let grace = server.sign_in("grace@example.com").await;
    let due = chrono::Utc::now().date_naive().to_string();
    let item = ada.item(&project, json!({ "title": "Fix it", "assignee_id": grace_id, "due_date": due })).await;
    let estimate = ada.call("POST", &format!("/projects/{id}/estimates"), json!({ "name": "Costs" })).await;
    let tomorrow = chrono::Utc::now().date_naive() + chrono::Days::new(1);
    let repeat = json!({ "details": { "title": "Patch", "type": "task" }, "every": 1, "unit": "day", "start_date": tomorrow.to_string(),
                         "is_for_sprint": false, "is_paused": false });
    ada.call("POST", &format!("/projects/{id}/repeats"), repeat).await;

    let archive = format!("/projects/{id}/archive");
    grace.refused("PUT", &archive, json!({ "is_archived": true }), StatusCode::FORBIDDEN, "admin").await;
    ada.call("PUT", &archive, json!({ "is_archived": true })).await;
    assert_eq!(ada.get("/projects").await[0]["is_archived"], true);
    assert_eq!(grace.get("/projects/put-away").await["archived"][0]["key"], "WEB");

    // Everything can still be read, even what only members see.
    assert_eq!(grace.get("/projects/WEB").await["is_archived"], true);
    grace.get("/items/by-key/WEB-1").await;
    grace.get(&format!("/estimates/{}", estimate["id"])).await;
    let change = json!({ "title": "Changed" });
    let path = format!("/items/{}", item["id"]);
    grace.refused("PATCH", &path, change.clone(), StatusCode::CONFLICT, "archived").await;
    ada.refused("PATCH", &format!("/projects/{id}"), json!({ "name": "New" }), StatusCode::CONFLICT, "archived").await;
    ada.refused("POST", &format!("/projects/{id}/pages"), change.clone(), StatusCode::CONFLICT, "archived").await;

    // It asks nobody for anything.
    assert_eq!(grace.get("/home").await["assigned"], json!([]));
    tell_about_due_dates(&server.app.db()).unwrap();
    let inbox = grace.get("/notifications").await;
    assert!(!inbox.to_string().contains("\"due\""), "{inbox}");
    project_hub::api::repeats::create_due(&server.app, tomorrow);
    assert_eq!(grace.get(&format!("/projects/{id}/items")).await.as_array().unwrap().len(), 1);

    ada.call("PUT", &archive, json!({ "is_archived": false })).await;
    grace.call("PATCH", &path, change).await;
    assert_eq!(grace.get("/home").await["assigned"][0]["title"], "Changed");
}

#[tokio::test]
async fn a_deleted_project_waits_30_days_and_then_goes_with_all_its_files() {
    let server = Server::new();
    let ada = server.set_up().await;
    // One with every kind of thing in it, and one that must be left alone.
    let new = json!({ "name": "Site", "key": "SITE", "template": "installation" });
    ada.call("POST", "/projects", new).await;
    let project = ada.get("/projects/SITE").await;
    let other = ada.project("KEEP").await;
    let id = &project["id"];
    ada.add_person("Grace", &project, "admin").await;
    ada.add_person("Mo", &project, "member").await;
    let (grace, mo) = (server.sign_in("grace@example.com").await, server.sign_in("mo@example.com").await);
    let item = grace.item(&project, json!({ "title": "Findable" })).await;
    let kept = ada.item(&other, json!({ "title": "Kept" })).await;
    for holder in [&item, &kept] {
        let path = format!("/items/{}/attachments?name=a.txt", holder["id"]);
        let (status, _, body) = server.request("POST", &path, &ada.cookie, b"hello".to_vec()).await;
        assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    }
    // Work that has moved can stay linked to work in the project it left.
    let linked = [item["id"].as_i64(), kept["id"].as_i64()];
    server.app.db().execute("INSERT INTO links (item_id, kind, other_id) VALUES (?, 'relates_to', ?)", linked).unwrap();
    ada.call("POST", &format!("/items/{}/comments", item["id"]), json!({ "body": "Hello" })).await;
    ada.call("POST", &format!("/items/{}/time", item["id"]), json!({ "day": "2027-01-04", "hours": 2, "note": "" }))
        .await;
    let sprint = json!({ "team_id": project["teams"][0]["id"], "name": "One" });
    let sprint = ada.call("POST", &format!("/projects/{id}/sprints"), sprint).await["id"].clone();
    ada.call("PATCH", &format!("/items/{}", item["id"]), json!({ "sprint_id": sprint })).await;
    ada.call("POST", &format!("/projects/{id}/estimates"), json!({ "name": "Costs" })).await;
    ada.call("POST", &format!("/projects/{id}/baselines"), json!({ "name": "Agreed" })).await;
    let files = || std::fs::read_dir(server.app.data_dir.join("files")).unwrap().count();
    assert_eq!(files(), 2);

    let delete = format!("/projects/{id}/delete");
    mo.refused("POST", &delete, json!({ "key": "SITE" }), StatusCode::FORBIDDEN, "admin").await;
    grace.refused("POST", &delete, json!({ "key": "KEEP" }), StatusCode::UNPROCESSABLE_ENTITY, "Type SITE").await;
    grace.call("POST", &delete, json!({ "key": "site" })).await;

    // It is gone from everywhere.
    grace.refused("GET", "/projects/SITE", json!(null), StatusCode::NOT_FOUND, "project").await;
    grace.refused("GET", "/items/by-key/SITE-1", json!(null), StatusCode::NOT_FOUND, "").await;
    assert_eq!(grace.get("/projects").await, json!([]));
    let found = grace.get("/search?q=Findable").await;
    assert!(!found.to_string().contains("SITE"), "{found}");
    assert_eq!(grace.get("/home").await["activity"], json!([]));
    let taken = json!({ "name": "Again", "key": "SITE" });
    ada.refused("POST", "/projects", taken, StatusCode::CONFLICT, "last 30 days").await;

    // Its admins can bring it back.
    assert_eq!(mo.get("/projects/put-away").await["deleted"], json!([]));
    assert_eq!(grace.get("/projects/put-away").await["deleted"][0]["deleted_by_name"], "Grace");
    grace.call("POST", &format!("/projects/{id}/restore"), json!(null)).await;
    grace.get("/items/by-key/SITE-1").await;

    grace.call("POST", &delete, json!({ "key": "SITE" })).await;
    bin::empty(&server.app).unwrap();
    assert_eq!(files(), 2);
    server.app.db().execute("UPDATE projects SET deleted_at = '2020-01-01T00:00:00Z' WHERE key = 'SITE'", []).unwrap();
    bin::empty(&server.app).unwrap();
    assert_eq!(files(), 1);
    assert_eq!(ada.get("/projects/put-away").await["deleted"], json!([]));
    let left: i64 = server
        .app
        .db()
        .query_row("SELECT count(*) FROM items JOIN projects ON key = 'KEEP'", [], |row| row.get(0))
        .unwrap();
    assert_eq!(left, 1);
    ada.get("/items/by-key/KEEP-1").await;
}

#[tokio::test]
async fn overviews_have_links() {
    let server = Server::new();
    let ada = server.set_up().await;
    let project = ada.project("WEB").await;
    ada.add_person("Vic", &project, "viewer").await;
    let vic = server.sign_in("vic@example.com").await;
    let path = format!("/projects/{}/links", project["id"]);
    let link = |title: &str, address: &str| json!({ "title": title, "address": address });
    let drawing = ada.call("POST", &path, link("Drawings", "https://files.example.com/a")).await["id"].clone();
    ada.call("POST", &path, link("", "mailto:site@example.com")).await;
    ada.refused("POST", &path, link("Bad", "javascript:alert(1)"), StatusCode::UNPROCESSABLE_ENTITY, "https://").await;
    vic.refused("POST", &path, link("Mine", "https://example.com"), StatusCode::FORBIDDEN, "member").await;
    ada.call("PUT", &format!("/project-links/{drawing}"), link("Plans", "https://files.example.com/b")).await;
    let links = vic.get("/projects/WEB").await["links"].clone();
    let titles: Vec<&Value> = links.as_array().unwrap().iter().map(|link| &link["title"]).collect();
    assert_eq!(titles, [&json!("mailto:site@example.com"), &json!("Plans")]);
    ada.call("DELETE", &format!("/project-links/{drawing}"), json!(null)).await;
    assert_eq!(vic.get("/projects/WEB").await["links"].as_array().unwrap().len(), 1);
}
