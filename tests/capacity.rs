//! Days off, and how much of someone's time each team has.

mod common;

use axum::http::StatusCode;
use common::Server;
use serde_json::{Value, json};

#[tokio::test]
async fn people_plan_their_own_time_and_admins_plan_anyones() {
    let server = Server::new();
    let ada = server.set_up().await;
    let (web, other) = (ada.project("WEB").await, ada.project("OPS").await);
    let bob = ada.add_person("Bob", &web, "member").await;
    let cat = ada.add_person("Cat", &web, "member").await;
    ada.add_person("Vic", &web, "viewer").await;
    ada.add_person("Zed", &other, "admin").await;
    let days_off = format!("/projects/{}/days-off", web["id"]);
    let off = |person: i64, start: &str, end: &str| json!({ "user_id": person, "start_date": start, "end_date": end });

    let as_bob = server.sign_in("bob@example.com").await;
    let id = as_bob.call("POST", &days_off, off(bob, "2027-01-04", "2027-01-06")).await["id"].clone();
    let only_admins = "Only a project admin";
    as_bob.refused("POST", &days_off, off(cat, "2027-01-04", "2027-01-04"), StatusCode::FORBIDDEN, only_admins).await;
    let mut half = off(cat, "2027-01-08", "2027-01-08");
    half["is_half"] = json!(true);
    let cats = ada.call("POST", &days_off, half).await["id"].clone();
    as_bob.refused("DELETE", &format!("{days_off}/{cats}"), json!(null), StatusCode::FORBIDDEN, only_admins).await;

    for (fields, status, words) in [
        (off(bob, "2027-01-06", "2027-01-07"), StatusCode::CONFLICT, "already have time off"),
        (off(bob, "2027-01-09", "2027-01-08"), StatusCode::UNPROCESSABLE_ENTITY, "before the end"),
        (off(bob, "2027-01-09", ""), StatusCode::UNPROCESSABLE_ENTITY, "first and last"),
        (off(bob, "2027-02-01", "2207-02-01"), StatusCode::UNPROCESSABLE_ENTITY, "at most a year"),
    ] {
        as_bob.refused("POST", &days_off, fields, status, words).await;
    }

    // The same days off show in every project the person is in, and only to people who do its work.
    let capacity = |project: &Value| format!("/projects/{}/capacity", project["id"]);
    assert_eq!(ada.get(&capacity(&other)).await["days_off"], json!([]));
    ada.call("PUT", &format!("/projects/{}/members/{bob}", other["id"]), json!({ "role": "member" })).await;
    assert_eq!(ada.get(&capacity(&other)).await["days_off"].as_array().unwrap().len(), 1);
    let found = as_bob.get(&capacity(&web)).await["days_off"].clone();
    assert_eq!((&found[0]["user_id"], &found[0]["is_half"]), (&json!(bob), &json!(false)));
    assert_eq!((&found[1]["user_id"], &found[1]["is_half"]), (&json!(cat), &json!(true)));
    for outsider in ["vic@example.com", "zed@example.com"] {
        let outsider = server.sign_in(outsider).await;
        let (status, _) = outsider.try_call("GET", &capacity(&web), json!(null)).await;
        assert!(status == StatusCode::FORBIDDEN || status == StatusCode::NOT_FOUND, "{status}");
    }
    // An admin of one project has no say over people who aren't in it.
    let zed = server.sign_in("zed@example.com").await;
    let elsewhere = format!("/projects/{}/days-off", other["id"]);
    zed.refused("DELETE", &format!("{elsewhere}/{cats}"), json!(null), StatusCode::NOT_FOUND, "person").await;

    as_bob.call("DELETE", &format!("{days_off}/{id}"), json!(null)).await;
    assert_eq!(as_bob.get(&capacity(&web)).await["days_off"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn a_team_has_a_share_of_each_persons_time() {
    let server = Server::new();
    let ada = server.set_up().await;
    let web = ada.project("WEB").await;
    let bob = ada.add_person("Bob", &web, "member").await;
    let cat = ada.add_person("Cat", &web, "member").await;
    let team = format!("/teams/{}", web["teams"][0]["id"]);
    let as_bob = server.sign_in("bob@example.com").await;
    as_bob.call("PATCH", &format!("{team}/members/{bob}"), json!({ "time_share": 60 })).await;
    let cats = format!("{team}/members/{cat}");
    as_bob.refused("PATCH", &cats, json!({ "time_share": 50 }), StatusCode::FORBIDDEN, "Only a project admin").await;
    ada.refused("PATCH", &cats, json!({ "time_share": 101 }), StatusCode::UNPROCESSABLE_ENTITY, "0 to 100").await;

    // Changing who is in the team leaves the others' time alone.
    ada.call("PATCH", &team, json!({ "member_ids": [1, bob] })).await;
    let capacity = ada.get(&format!("/projects/{}/capacity", web["id"])).await;
    let share = |person: i64| {
        let shares = capacity["time_shares"].as_array().unwrap();
        shares.iter().find(|share| share["user_id"] == person).map(|share| share["time_share"].as_f64().unwrap())
    };
    assert_eq!((share(1), share(bob), share(cat)), (Some(100.0), Some(60.0), None));
    ada.refused("PATCH", &cats, json!({ "time_share": 50 }), StatusCode::UNPROCESSABLE_ENTITY, "isn't in this team")
        .await;
}
