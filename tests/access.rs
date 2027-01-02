//! The audit log, seeing and ending sign-ins, and access tokens for scripts.

mod common;

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use common::{PASSWORD, Server};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;

/// Asks for something the way a script does, with an access token and no cookie.
async fn script(server: &Server, token: &str, method: &str, path: &str, body: Value) -> (StatusCode, Value) {
    let request = Request::builder()
        .method(method)
        .uri(path)
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .body(Body::from(body.to_string()))
        .unwrap();
    let response = project_hub::api::router(server.app.clone()).oneshot(request).await.unwrap();
    let status = response.status();
    let body = response.into_body().collect().await.unwrap().to_bytes();
    (status, serde_json::from_slice(&body).unwrap_or(Value::Null))
}

async fn make_token(person: &common::Person<'_>, name: &str, can_write: bool, days: Option<i64>) -> String {
    let new = json!({ "name": name, "can_write": can_write, "days": days, "password": PASSWORD });
    person.call("POST", "/me/tokens", new).await["token"].as_str().unwrap().to_owned()
}

#[tokio::test(flavor = "multi_thread")]
async fn scripts_act_as_whoever_made_their_token() {
    let server = Server::new();
    let ada = server.set_up().await;
    let project = ada.project("WEB").await;
    ada.project("OPS").await;
    let grace_id = ada.add_person("Grace", &project, "member").await;
    let grace = server.sign_in("grace@example.com").await;

    let new = json!({ "name": "Report", "can_write": false, "password": "wrong" });
    grace.refused("POST", "/me/tokens", new, StatusCode::UNPROCESSABLE_ENTITY, "password").await;
    let reader = make_token(&grace, "Report", false, Some(30)).await;
    let writer = make_token(&grace, "Import", true, None).await;
    let list = grace.get("/me/tokens").await;
    assert_eq!((&list[0]["name"], &list[0]["last_day"]), (&json!("Import"), &json!(null)));
    assert!(!list.to_string().contains(&reader));

    let (status, projects) = script(&server, &reader, "GET", "/api/projects", json!(null)).await;
    assert_eq!((status, projects.as_array().unwrap().len()), (StatusCode::OK, 1));
    let items = format!("/api/projects/{}/items", project["id"]);
    let work = json!({ "title": "From a script" });
    assert_eq!(script(&server, &reader, "POST", &items, work.clone()).await.0, StatusCode::FORBIDDEN);
    assert_eq!(script(&server, &writer, "POST", &items, work).await.0, StatusCode::OK);
    let item = grace.get("/items/by-key/WEB-1").await;
    assert_eq!(item["created_by_name"], "Grace", "{item}");
    assert!(script(&server, "projecthub_nonsense", "GET", "/api/me", json!(null)).await.0 == StatusCode::UNAUTHORIZED);

    // A stolen token can't be used to take over the account, or the installation.
    let boss = make_token(&ada, "Boss", true, None).await;
    for (token, method, path, body) in [
        (&writer, "GET", "/api/me/tokens", json!(null)),
        (&writer, "GET", "/api/me/sign-ins", json!(null)),
        (&writer, "POST", "/api/me/password", json!({ "current": PASSWORD, "new": "another password" })),
        (&writer, "POST", "/api/me/two-step", json!({ "password": PASSWORD })),
        (&boss, "POST", "/api/users", json!({ "name": "X", "email": "x@example.com", "password": PASSWORD })),
        (&boss, "GET", "/api/admin/backup", json!(null)),
        (&boss, "GET", "/api/audit", json!(null)),
    ] {
        assert_eq!(script(&server, token, method, path, body).await.0, StatusCode::FORBIDDEN, "{path}");
    }

    // Tokens run out, and can be deleted by their owner only.
    server.app.db().execute("UPDATE access_tokens SET last_day = '2020-01-01' WHERE name = 'Report'", []).unwrap();
    assert_eq!(script(&server, &reader, "GET", "/api/projects", json!(null)).await.0, StatusCode::UNAUTHORIZED);
    let import = format!("/me/tokens/{}", list[0]["id"]);
    ada.refused("DELETE", &import, json!(null), StatusCode::NOT_FOUND, "token").await;
    grace.call("DELETE", &import, json!(null)).await;
    assert_eq!(script(&server, &writer, "GET", "/api/projects", json!(null)).await.0, StatusCode::UNAUTHORIZED);

    // Turning off someone's account stops their scripts for good.
    let last = make_token(&grace, "Last", false, None).await;
    for is_active in [false, true] {
        ada.call("PATCH", &format!("/users/{grace_id}"), json!({ "is_active": is_active })).await;
        assert_eq!(script(&server, &last, "GET", "/api/projects", json!(null)).await.0, StatusCode::UNAUTHORIZED);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn every_address_in_the_guide_exists() {
    let guide = include_str!("../web/src/api-guide.md");
    let server = Server::new();
    let ada = server.set_up().await;
    ada.project("WEB").await;
    let token = make_token(&ada, "Guide", true, None).await;
    let mut tried = 0;
    for line in guide.lines() {
        let cells: Vec<&str> = line.split('|').map(str::trim).collect();
        if let [_, method @ ("GET" | "POST" | "PATCH" | "DELETE"), address, ..] = cells[..] {
            let path = address.trim_matches('`');
            let (status, answer) = script(&server, &token, method, path, json!({})).await;
            let message = answer["error"].as_str().unwrap_or_default();
            assert!(status != StatusCode::METHOD_NOT_ALLOWED && message != "That address was not found.", "{line}");
            assert!(!status.is_server_error(), "{line}");
            tried += 1;
        }
    }
    assert!(tried > 20, "{tried}");
}

#[tokio::test(flavor = "multi_thread")]
async fn people_see_and_end_their_sign_ins() {
    let server = Server::new();
    let ada = server.set_up().await;
    let (phone, tablet) = (server.sign_in("ada@example.com").await, server.sign_in("ada@example.com").await);
    let list = ada.get("/me/sign-ins").await;
    assert_eq!(list.as_array().unwrap().len(), 3);
    assert_eq!((&list[0]["is_this"], &list[1]["is_this"]), (&json!(true), &json!(false)));
    assert!(list[0]["started_at"].is_string());

    let phones = phone.get("/me/sign-ins").await[0]["id"].as_str().unwrap().to_owned();
    ada.call("DELETE", &format!("/me/sign-ins/{phones}"), json!(null)).await;
    assert_eq!(phone.try_call("GET", "/me", json!(null)).await.0, StatusCode::UNAUTHORIZED);
    tablet.get("/me").await;
    ada.call("DELETE", "/me/sign-ins", json!(null)).await;
    assert_eq!(tablet.try_call("GET", "/me", json!(null)).await.0, StatusCode::UNAUTHORIZED);
    assert_eq!(ada.get("/me/sign-ins").await.as_array().unwrap().len(), 1);

    // Nobody can end someone else's.
    let project = ada.project("WEB").await;
    ada.add_person("Grace", &project, "member").await;
    let grace = server.sign_in("grace@example.com").await;
    let mine = ada.get("/me/sign-ins").await[0]["id"].as_str().unwrap().to_owned();
    grace.refused("DELETE", &format!("/me/sign-ins/{mine}"), json!(null), StatusCode::NOT_FOUND, "sign-in").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_audit_log_says_who_did_what() {
    let server = Server::new();
    let ada = server.set_up().await;
    let project = ada.project("WEB").await;
    let grace_id = ada.add_person("Grace", &project, "member").await;
    for email in ["grace@example.com", "hunter2 secret"] {
        let wrong = json!({ "email": email, "password": "not the right one" }).to_string().into_bytes();
        server.request("POST", "/login", "", wrong).await;
    }
    let grace = server.sign_in("grace@example.com").await;
    ada.call("PATCH", &format!("/users/{grace_id}"), json!({ "name": "Grace H", "is_admin": true })).await;
    ada.call("PUT", &format!("/projects/{}/members/{grace_id}", project["id"]), json!({ "role": "viewer" })).await;
    ada.call("PATCH", "/settings", json!({ "currency": "EUR" })).await;
    grace.call("POST", &format!("/projects/{}/delete", project["id"]), json!({ "key": "WEB" })).await;

    let log = ada.get("/audit").await;
    let lines: Vec<String> =
        log.as_array().unwrap().iter().rev().map(|l| format!("{} {}", l["name"], l["what"]).replace('"', "")).collect();
    assert_eq!(
        lines,
        [
            "Ada set up Project Hub",
            "Ada created the project WEB (WEB)",
            "Ada added Grace (grace@example.com)",
            "Ada added Grace to WEB (WEB) as member",
            " Someone failed to sign in as grace@example.com",
            // What looks like a password in the wrong box is left out.
            " Someone failed to sign in",
            "Grace signed in",
            "Ada changed the name of Grace to Grace H",
            "Ada made Grace an administrator",
            "Ada changed Grace H from member to viewer in WEB (WEB)",
            "Ada changed the currency to EUR",
            "Grace H deleted the project WEB (WEB)",
        ]
    );

    let settings = ada.get("/audit?kind=settings").await;
    assert_eq!(settings.as_array().unwrap().len(), 2);
    let hers = ada.get(&format!("/audit?user_id={grace_id}")).await;
    assert_eq!(hers.as_array().unwrap().len(), 2);
    let older = ada.get(&format!("/audit?before={}", log[9]["id"])).await;
    assert_eq!(older.as_array().unwrap().len(), 2);
    let (status, _, file) = server.request("GET", "/audit/export", &ada.cookie, Vec::new()).await;
    assert_eq!(status, StatusCode::OK);
    assert!(String::from_utf8(file).unwrap().contains("changed the currency to EUR"));

    ada.call("PATCH", &format!("/users/{grace_id}"), json!({ "is_admin": false })).await;
    let grace = server.sign_in("grace@example.com").await;
    grace.refused("GET", "/audit", json!(null), StatusCode::FORBIDDEN, "administrator").await;
}
