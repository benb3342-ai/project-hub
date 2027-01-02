//! Votes, and work that only some people can see.

mod common;

use axum::http::StatusCode;
use common::{Person, Server};
use serde_json::{Value, json};

#[tokio::test(flavor = "multi_thread")]
async fn everyone_has_one_vote() {
    let server = Server::new();
    let ada = server.set_up().await;
    let project = ada.project("WEB").await;
    ada.add_person("Vera", &project, "viewer").await;
    let item = ada.item(&project, json!({ "title": "Add a dark theme" })).await;
    let vera = server.sign_in("vera@example.com").await;

    let path = format!("/items/{}/vote", item["id"]);
    for person in [&ada, &vera, &vera] {
        person.call("PUT", &path, json!(null)).await;
    }
    let names =
        |item: &Value| item["voters"].as_array().unwrap().iter().map(|one| one["name"].clone()).collect::<Vec<_>>();
    assert_eq!(names(&vera.get("/items/by-key/WEB-1").await), ["Ada", "Vera"]);
    assert_eq!(ada.get(&format!("/projects/{}/items", project["id"])).await[0]["votes"], 2);
    vera.call("DELETE", &path, json!(null)).await;
    assert_eq!(names(&vera.get("/items/by-key/WEB-1").await), ["Ada"]);
    // Nobody is told, and the history says nothing.
    assert_eq!(ada.get("/items/by-key/WEB-1").await["activity"].as_array().unwrap().len(), 1);
}

/// Everything a member can read that might give away the title of private work.
async fn everything(person: &Person<'_>, project: &Value, others: &[String]) -> String {
    let id = &project["id"];
    let mut read = String::new();
    let mut paths: Vec<String> = [
        "/projects/WEB",
        "/home",
        "/notifications",
        "/search?q=wal",
        "/timesheet?day=2027-03-01",
        "/time-report?from=2027-01-01&to=2027-12-31&rows=item",
        "/items/by-key/WEB-1",
        "/projects",
    ]
    .map(str::to_owned)
    .into();
    for part in [
        "items",
        "items?q=wal",
        "pages",
        "timeline",
        "workload",
        "planning",
        "capacity",
        "flow?days=30",
        "times?days=30",
        "velocity",
        "estimates",
        "status-reports",
        "bin",
        "requests",
        "repeats",
        "rules",
    ] {
        paths.push(format!("/projects/{id}/{part}"));
    }
    paths.extend_from_slice(others);
    for path in paths {
        read += &format!("{path}: {}\n", person.get(&path).await);
    }
    read
}

#[tokio::test(flavor = "multi_thread")]
async fn private_work_is_hidden_everywhere() {
    let server = Server::new();
    let ada = server.set_up().await;
    let project = ada.project("WEB").await;
    let grace_id = ada.add_person("Grace", &project, "member").await;
    let alan_id = ada.add_person("Alan", &project, "member").await;
    let vera_id = ada.add_person("Vera", &project, "viewer").await;
    let grace = server.sign_in("grace@example.com").await;
    let alan = server.sign_in("alan@example.com").await;
    let vera = server.sign_in("vera@example.com").await;
    let sprint = ada
        .call(
            "POST",
            &format!("/projects/{}/sprints", project["id"]),
            json!({ "name": "One", "start_date": "2027-03-01", "end_date": "2027-03-12" }),
        )
        .await;
    ada.call("POST", &format!("/sprints/{}/start", sprint["id"]), json!({})).await;

    // While anyone can see it, it gets connected to everything that Alan can see.
    let open = ada.item(&project, json!({ "title": "Plan the office move", "assignee_id": alan_id })).await;
    let dates = json!({ "title": "walrus epic", "type": "epic", "start_date": "2027-03-01", "due_date": "2027-03-05" });
    let epic = grace.item(&project, dates).await;
    let secret = json!({
        "title": "walrus task", "description": "walrus", "parent_id": epic["id"], "sprint_id": sprint["id"], "points": 5,
        "hours": 3, "start_date": "2027-03-01", "due_date": "2027-03-05",
    });
    let secret = grace.item(&project, secret).await;
    let secret_path = format!("/items/{}", secret["id"]);
    grace.call("PATCH", &format!("/items/{}", open["id"]), json!({ "parent_id": epic["id"] })).await;
    grace.call("PUT", &format!("/items/{}/links/relates_to/{}", open["id"], secret["id"]), json!(null)).await;
    grace.call("PUT", &format!("/items/{}/waits-for/{}", open["id"], secret["id"]), json!(null)).await;
    alan.call("PUT", &format!("{secret_path}/follow"), json!(null)).await;
    grace.call("POST", &format!("{secret_path}/comments"), json!({ "body": "walrus @Alan" })).await;
    alan.call("POST", &format!("{secret_path}/time"), json!({ "day": "2027-03-01", "hours": 2, "note": "walrus" }))
        .await;
    let baseline =
        ada.call("POST", &format!("/projects/{}/baselines", project["id"]), json!({ "name": "March" })).await;
    let others = [format!("/baselines/{}", baseline["id"]), format!("/sprints/{}/report", sprint["id"])];
    let before = everything(&alan, &project, &others).await;
    for path in ["/notifications", "/search", "/time-report", "/timesheet", "/baselines", "/sprints", "/items/by-key"] {
        let line = before.lines().find(|line| line.starts_with(path)).unwrap();
        assert!(line.contains("walrus"), "this test should look at something that shows the title: {line}");
    }

    // Grace makes both private. Then there is no sign of either, except to those who may see them.
    for id in [&secret["id"], &epic["id"]] {
        let item = grace.call("PATCH", &format!("/items/{id}"), json!({ "is_private": true })).await;
        assert_eq!((&item["is_private"], &item["reader_ids"]), (&json!(true), &json!([])));
    }
    grace.call("POST", &format!("{secret_path}/comments"), json!({ "body": "walrus again @Alan @Vera" })).await;
    let report = json!({ "day": "2027-03-03", "period": 14, "health": "on_track", "summary": "Fine", "risks": "" });
    let report = grace.call("POST", &format!("/projects/{}/status-reports", project["id"]), report).await;
    let template = json!({ "name": "Moves", "with_work": true, "with_pages": false });
    ada.call("POST", &format!("/projects/{}/save-as-template", project["id"]), template).await;
    let others = [&others[..], &[format!("/status-reports/{}", report["id"]), "/project-templates".into()]].concat();
    let seen = everything(&alan, &project, &others).await;
    for line in seen.lines() {
        assert!(!line.contains("walrus"), "{line}");
    }
    assert!(!vera.get(&format!("/projects/{}/items", project["id"])).await.to_string().contains("walrus"));
    let file = json!({ "item_ids": [open["id"], secret["id"], epic["id"]] });
    for kind in ["items", "time"] {
        let path = format!("/projects/{}/{kind}/export", project["id"]);
        let (_, _, text) = server.request("POST", &path, &alan.cookie, file.to_string().into_bytes()).await;
        let text = String::from_utf8(text).unwrap();
        assert!(!text.contains("walrus"), "{text}");
    }
    let history = alan.get("/items/by-key/WEB-1").await["activity"].to_string();
    assert!(history.contains("WEB-3 (private)"), "{history}");

    // Knowing its number doesn't help.
    alan.refused("GET", "/items/by-key/WEB-3", json!(null), StatusCode::NOT_FOUND, "").await;
    for (method, path, body) in [
        ("PATCH", secret_path.clone(), json!({ "title": "Mine" })),
        ("POST", format!("{secret_path}/comments"), json!({ "body": "Hello" })),
        ("POST", format!("{secret_path}/copy"), json!({ "title": "Mine", "with_children": false })),
        ("POST", format!("{secret_path}/time"), json!({ "day": "2027-03-01", "hours": 1 })),
        ("PUT", format!("{secret_path}/vote"), json!(null)),
        ("PUT", format!("{secret_path}/follow"), json!(null)),
        ("PUT", format!("/items/{}/waits-for/{}", open["id"], secret["id"]), json!(null)),
        ("PATCH", format!("/items/{}", open["id"]), json!({ "parent_id": secret["id"] })),
    ] {
        let (status, answer) = alan.try_call(method, &path, body).await;
        assert!(
            status == StatusCode::NOT_FOUND || status == StatusCode::UNPROCESSABLE_ENTITY,
            "{path}: {status} {answer}"
        );
        assert!(!answer.to_string().contains("walrus"), "{answer}");
    }

    // The sums that everyone shares still count it.
    let days = alan.get(&format!("/sprints/{}/burndown", sprint["id"])).await["days"].clone();
    assert_eq!(days[0]["total_points"], 5.0);

    // Admins see it, and so does anyone it is shared with or given to.
    assert_eq!(ada.get("/items/by-key/WEB-3").await["title"], "walrus task");
    grace.call("PATCH", &secret_path, json!({ "reader_ids": [vera_id] })).await;
    assert_eq!(vera.get("/items/by-key/WEB-3").await["title"], "walrus task");
    grace.call("PATCH", &secret_path, json!({ "helper_ids": [alan_id], "reader_ids": [] })).await;
    assert_eq!(alan.get("/items/by-key/WEB-3").await["parent_id"], json!(null), "the epic is still private");
    vera.refused("GET", "/items/by-key/WEB-3", json!(null), StatusCode::NOT_FOUND, "").await;

    // Alan doesn't lose it by handing it over.
    let item = alan.call("PATCH", &secret_path, json!({ "helper_ids": [], "assignee_id": grace_id })).await;
    assert_eq!(item["reader_ids"], json!([alan_id]));

    // Work made inside it starts private, for the same people.
    let inside = json!({ "title": "walrus detail", "type": "task", "parent_id": epic["id"] });
    let inside = grace.item(&project, inside).await;
    assert_eq!(inside["is_private"], true);
    alan.refused(
        "GET",
        &format!("/items/by-key/{}", inside["key"].as_str().unwrap()),
        json!(null),
        StatusCode::NOT_FOUND,
        "",
    )
    .await;

    // It can be opened up again.
    grace.call("PATCH", &secret_path, json!({ "is_private": false })).await;
    assert_eq!(vera.get("/items/by-key/WEB-3").await["title"], "walrus task");
}
