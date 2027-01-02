//! Planning poker, and sprints that start and finish by themselves.

mod common;

use axum::http::StatusCode;
use chrono::{Days, NaiveDate, Utc};
use common::Server;
use project_hub::api::sprint_routines::run_due;
use serde_json::{Value, json};

const WRONG: StatusCode = StatusCode::UNPROCESSABLE_ENTITY;

fn from_now(days: i64) -> NaiveDate {
    let today = Utc::now().date_naive();
    if days < 0 { today - Days::new(days.unsigned_abs()) } else { today + Days::new(days as u64) }
}

#[tokio::test]
async fn cards_stay_secret_until_they_are_shown() {
    let server = Server::new();
    let ada = server.set_up().await;
    let project = ada.project("WEB").await;
    for (name, role) in [("Grace", "member"), ("Vic", "viewer")] {
        ada.add_person(name, &project, role).await;
    }
    let grace = server.sign_in("grace@example.com").await;
    let vic = server.sign_in("vic@example.com").await;
    let poker = format!("/teams/{}/poker", project["teams"][0]["id"]);
    let (card, show) = (format!("{poker}/card"), format!("{poker}/show"));
    let story = ada.item(&project, json!({ "title": "Order racks" })).await["id"].clone();
    let other = ada.item(&project, json!({ "title": "Fit racks" })).await["id"].clone();
    let epic = ada.item(&project, json!({ "title": "Office", "type": "epic" })).await["id"].clone();
    let secret = ada.item(&project, json!({ "title": "Redundancies", "is_private": true })).await["id"].clone();

    assert_eq!(grace.get(&poker).await["item_id"], Value::Null);
    vic.refused("GET", &poker, json!({}), StatusCode::FORBIDDEN, "").await;
    ada.refused("PUT", &poker, json!({ "item_id": epic }), WRONG, "a story, task or bug").await;
    ada.refused("PUT", &poker, json!({ "item_id": secret }), WRONG, "Private work").await;
    ada.call("PUT", &poker, json!({ "item_id": story })).await;
    ada.refused("POST", &show, json!({}), StatusCode::CONFLICT, "Nobody has picked").await;
    ada.call("PUT", &card, json!({ "item_id": story, "points": 3 })).await;
    grace.call("PUT", &card, json!({ "item_id": story, "points": 8 })).await;
    grace.call("PUT", &card, json!({ "item_id": story, "points": null })).await;
    grace.call("PUT", &card, json!({ "item_id": story, "points": 5 })).await;
    grace.refused("PUT", &card, json!({ "item_id": story, "points": -1 }), WRONG, "").await;

    let points = |round: &Value| {
        let cards = round["cards"].as_array().unwrap();
        cards
            .iter()
            .map(|card| (card["user_name"].as_str().unwrap().to_owned(), card["points"].as_f64()))
            .collect::<Vec<_>>()
    };
    let named = |ada: Option<f64>, grace: Option<f64>| vec![("Ada".to_owned(), ada), ("Grace".to_owned(), grace)];
    assert_eq!(points(&ada.get(&poker).await), named(Some(3.0), None));
    assert_eq!(points(&grace.get(&poker).await), named(None, Some(5.0)));
    grace.call("POST", &show, json!({})).await;
    assert_eq!(points(&ada.get(&poker).await), named(Some(3.0), Some(5.0)));
    grace
        .refused("PUT", &card, json!({ "item_id": story, "points": 3 }), StatusCode::CONFLICT, "already showing")
        .await;

    // The next piece of work starts with no cards, and a late card for the last one doesn't count.
    ada.call("PUT", &poker, json!({ "item_id": other })).await;
    let round = grace.get(&poker).await;
    assert_eq!((&round["is_shown"], &round["cards"]), (&json!(false), &json!([])));
    grace.refused("PUT", &card, json!({ "item_id": story, "points": 3 }), StatusCode::CONFLICT, "moved on").await;

    // Making it private ends the round.
    ada.call("PATCH", &format!("/items/{other}"), json!({ "is_private": true })).await;
    assert_eq!(ada.get(&poker).await["item_id"], Value::Null);
    ada.call("DELETE", &poker, json!({})).await;
}

#[tokio::test]
async fn sprints_start_and_roll_over_by_themselves() {
    let server = Server::new();
    let ada = server.set_up().await;
    let project = ada.project("WEB").await;
    ada.add_person("Grace", &project, "member").await;
    let grace = server.sign_in("grace@example.com").await;
    let routine = format!("/teams/{}/sprint-routine", project["teams"][0]["id"]);
    let sprints = async || ada.get("/projects/WEB").await["sprints"].as_array().unwrap().clone();
    let line = |sprint: &Value| {
        ["name", "status", "start_date", "end_date"]
            .map(|field| sprint[field].as_str().unwrap_or("none").to_owned())
            .join(" ")
    };
    let expected = |name: &str, status: &str, start: i64, end: i64| {
        format!("{name} {status} {} {}", from_now(start), from_now(end))
    };

    grace.refused("PUT", &routine, json!({ "weeks": 2 }), StatusCode::FORBIDDEN, "").await;
    ada.refused("PUT", &routine, json!({ "weeks": 0 }), WRONG, "1 to 8 weeks").await;

    // With nothing planned, it makes the first sprint, but waits for the day.
    ada.call("PUT", &routine, json!({ "weeks": 2, "starts_on": from_now(3).to_string() })).await;
    assert_eq!(ada.get("/projects/WEB").await["teams"][0]["sprint_weeks"], 2);
    let now = sprints().await;
    assert_eq!(now.iter().map(line).collect::<Vec<_>>(), [expected("Sprint 1", "planned", 3, 16)]);
    let first = now[0]["id"].clone();

    let item = async |title: &str, sprint: &Value| {
        ada.item(&project, json!({ "title": title, "sprint_id": sprint, "points": 3 })).await["id"].clone()
    };
    let finished = item("Order racks", &first).await;
    let unfinished = item("Fit racks", &first).await;
    let hidden = item("Redundancies", &first).await;
    ada.call("PATCH", &format!("/items/{hidden}"), json!({ "is_private": true })).await;
    let done =
        project["states"].as_array().unwrap().iter().find(|state| state["category"] == "done").unwrap()["id"].clone();

    run_due(&server.app, from_now(2));
    assert_eq!(sprints().await.len(), 1);
    run_due(&server.app, from_now(3));
    let now = sprints().await;
    assert_eq!(
        now.iter().map(line).collect::<Vec<_>>(),
        [expected("Sprint 1", "active", 3, 16), expected("Sprint 2", "planned", 17, 30)]
    );
    let second = now[1]["id"].clone();
    ada.call("PATCH", &format!("/items/{finished}"), json!({ "state_id": done })).await;

    // The last day still belongs to the sprint. The day after, what is left moves on.
    run_due(&server.app, from_now(16));
    assert_eq!(sprints().await[0]["status"], "active");
    run_due(&server.app, from_now(17));
    run_due(&server.app, from_now(17));
    let now = sprints().await;
    assert_eq!(
        now.iter().map(line).collect::<Vec<_>>(),
        [
            expected("Sprint 1", "completed", 3, 16),
            expected("Sprint 2", "active", 17, 30),
            expected("Sprint 3", "planned", 31, 44)
        ]
    );
    let items = ada.get(&format!("/projects/{}/items", project["id"])).await;
    for (id, sprint) in [(&finished, &first), (&unfinished, &second), (&hidden, &second)] {
        let found = items.as_array().unwrap().iter().find(|item| &item["id"] == id).unwrap();
        assert_eq!(&found["sprint_id"], sprint);
    }
    let report = ada.get(&format!("/sprints/{second}/report")).await;
    assert!(report["work"].as_array().unwrap().iter().all(|work| work["is_planned"] == true));

    // After a long time off, the next one keeps to the same day of the week, and none are made for the gap.
    run_due(&server.app, from_now(17 + 14 * 4 + 1));
    let now = sprints().await;
    assert_eq!(line(&now[2]), expected("Sprint 3", "active", 73, 86));
    assert_eq!(line(&now[3]), expected("Sprint 4", "planned", 87, 100));
    assert_eq!(now.len(), 4);

    // Turning it off leaves everything as it is.
    ada.call("DELETE", &routine, json!({})).await;
    run_due(&server.app, from_now(200));
    assert_eq!(sprints().await, now);
}

#[tokio::test]
async fn automatic_sprints_follow_what_is_there() {
    let server = Server::new();
    let ada = server.set_up().await;
    let project = ada.project("WEB").await;
    let sprint = async |name: &str, dates: Value| {
        let mut new = json!({ "name": name });
        new.as_object_mut().unwrap().extend(dates.as_object().unwrap().clone());
        ada.call("POST", &format!("/projects/{}/sprints", project["id"]), new).await["id"].clone()
    };
    // Twelve days long, as when sprints run from a Monday to a Friday, and already over.
    let dates = json!({ "start_date": from_now(-13).to_string(), "end_date": from_now(-2).to_string() });
    let old = sprint("Alpha 9", dates).await;
    ada.call("POST", &format!("/sprints/{old}/start"), json!({})).await;
    sprint("Cabling", json!({})).await;
    ada.call("PUT", &format!("/teams/{}/sprint-routine", project["teams"][0]["id"]), json!({ "weeks": 2 })).await;

    let now = ada.get("/projects/WEB").await["sprints"].clone();
    assert_eq!((&now[0]["status"], &now[1]["status"]), (&json!("completed"), &json!("planned")));
    assert_eq!(now[1]["start_date"], from_now(1).to_string());
    assert_eq!(now[1]["end_date"], from_now(12).to_string());
    run_due(&server.app, from_now(1));
    let now = ada.get("/projects/WEB").await["sprints"].clone();
    assert_eq!((&now[1]["status"], &now[2]["name"]), (&json!("active"), &json!("Cabling 2")));
    assert_eq!(now[2]["start_date"], from_now(15).to_string());
}
