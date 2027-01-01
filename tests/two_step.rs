//! Signing in with a code from a phone app as well as a password.

mod common;

use axum::http::StatusCode;
use chrono::Utc;
use common::{PASSWORD, Person, Server};
use project_hub::two_step::{STEP, code_at};
use serde_json::{Value, json};

/// The code an app would show, some steps from now.
fn code(secret: &str, offset: i64) -> String {
    code_at(secret, Utc::now().timestamp() / STEP + offset).unwrap()
}

/// Turns it on, and returns the secret and the recovery codes.
async fn turn_on(person: &Person<'_>) -> (String, Vec<String>) {
    let started = person.call("POST", "/me/two-step", json!({ "password": PASSWORD })).await;
    let secret = started["secret"].as_str().unwrap().to_owned();
    assert!(started["picture"].as_str().unwrap().contains("<svg"));
    let codes = person.call("POST", "/me/two-step/on", json!({ "code": code(&secret, -1) })).await;
    (secret, serde_json::from_value(codes["recovery_codes"].clone()).unwrap())
}

async fn log_in(server: &Server, code: &str) -> (StatusCode, String, Value) {
    let body = json!({ "email": "ada@example.com", "password": PASSWORD, "code": code });
    let (status, cookie, body) = server.request("POST", "/login", "", body.to_string().into_bytes()).await;
    (status, cookie, serde_json::from_slice(&body).unwrap())
}

#[tokio::test]
async fn a_code_is_needed_once_it_is_on() {
    let server = Server::new();
    let ada = server.set_up().await;
    let wrong = json!({ "password": "not my password" });
    ada.refused("POST", "/me/two-step", wrong, StatusCode::UNPROCESSABLE_ENTITY, "password isn't right").await;

    // Starting isn't enough: until a code has been typed, signing in works as before.
    ada.call("POST", "/me/two-step", json!({ "password": PASSWORD })).await;
    assert_eq!(ada.get("/me").await["is_two_step_on"], false);
    assert!(!log_in(&server, "").await.1.is_empty());
    let bad = json!({ "code": "abc" });
    ada.refused("POST", "/me/two-step/on", bad, StatusCode::UNPROCESSABLE_ENTITY, "code isn't right").await;

    let (secret, recovery) = turn_on(&ada).await;
    assert_eq!(recovery.len(), 10);
    assert_eq!(ada.get("/me").await["is_two_step_on"], true);
    ada.refused("POST", "/me/two-step", json!({ "password": PASSWORD }), StatusCode::CONFLICT, "already on").await;

    let (status, cookie, body) = log_in(&server, "").await;
    assert_eq!((status, cookie.as_str(), &body["needs_code"]), (StatusCode::OK, "", &json!(true)));
    let (status, cookie, _) = log_in(&server, "000 000 0").await;
    assert_eq!((status, cookie.as_str()), (StatusCode::UNAUTHORIZED, ""));

    // Apps show codes with a space in the middle. Each works once.
    let now = code(&secret, 0);
    let spaced = format!("{} {}", &now[..3], &now[3..]);
    assert!(!log_in(&server, &spaced).await.1.is_empty());
    assert_eq!(log_in(&server, &now).await.0, StatusCode::UNAUTHORIZED);

    // So do recovery codes, however they are typed.
    assert!(!log_in(&server, &recovery[0].to_lowercase()).await.1.is_empty());
    assert_eq!(log_in(&server, &recovery[0]).await.0, StatusCode::UNAUTHORIZED);
    let new = ada.call("POST", "/me/two-step/codes", json!({ "password": PASSWORD })).await;
    assert_eq!(log_in(&server, &recovery[1]).await.0, StatusCode::UNAUTHORIZED);
    assert!(!log_in(&server, new["recovery_codes"][0].as_str().unwrap()).await.1.is_empty());

    ada.call("POST", "/me/two-step/off", json!({ "password": PASSWORD })).await;
    assert!(!log_in(&server, "").await.1.is_empty());
}

#[tokio::test]
async fn codes_cannot_be_guessed_over_and_over() {
    let server = Server::new();
    let ada = server.set_up().await;
    let (secret, _) = turn_on(&ada).await;
    for _ in 0..10 {
        log_in(&server, "nonsense").await;
    }
    assert_eq!(log_in(&server, &code(&secret, 0)).await.0, StatusCode::TOO_MANY_REQUESTS);
}

#[tokio::test]
async fn an_administrator_can_let_someone_in() {
    let server = Server::new();
    let ada = server.set_up().await;
    let project = ada.project("WEB").await;
    let id = ada.add_person("Grace", &project, "member").await;
    let grace = server.sign_in("grace@example.com").await;
    turn_on(&grace).await;
    let people = ada.get("/users").await;
    assert_eq!(people.as_array().unwrap().iter().filter(|person| person["is_two_step_on"] == true).count(), 1);
    assert!(grace.get("/users").await[0].get("is_two_step_on").is_none());

    let off = json!({ "turn_off_two_step": true });
    grace.refused("PATCH", &format!("/users/{id}"), off.clone(), StatusCode::FORBIDDEN, "administrator").await;
    ada.refused("PATCH", "/users/1", off.clone(), StatusCode::UNPROCESSABLE_ENTITY, "your account page").await;
    ada.call("PATCH", &format!("/users/{id}"), off).await;
    server.sign_in("grace@example.com").await.get("/me").await;
}
