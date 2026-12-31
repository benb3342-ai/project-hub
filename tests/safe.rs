//! Tests for SAFe planning: Planning Intervals, objectives and ranking features.

mod common;

use axum::http::StatusCode;
use common::{Person, Server};
use serde_json::{Value, json};

const WRONG: StatusCode = StatusCode::UNPROCESSABLE_ENTITY;

/// A project with two teams and an interval of three two-week sprints. 4 January 2027 is a Monday.
async fn set_up(ada: &Person<'_>) -> Value {
    let project = ada.project("WEB").await;
    let path = format!("/projects/{}", project["id"]);
    ada.call("PATCH", &path, json!({ "is_safe_on": true })).await;
    ada.call("POST", &format!("{path}/teams"), json!({ "name": "Networks" })).await;
    ada.call("POST", &format!("{path}/intervals"), interval("PI 1", "2027-01-04")).await;
    ada.get("/projects/WEB").await
}

fn interval(name: &str, start: &str) -> Value {
    json!({ "name": name, "start_date": start, "sprint_count": 3, "sprint_weeks": 2, "is_innovation_last": true })
}

/// A team's sprint, counting teams and steps from 0.
fn sprint(project: &Value, team: usize, step: usize) -> Value {
    let team_id = &project["teams"][team]["id"];
    let sprints = project["sprints"].as_array().unwrap();
    sprints.iter().filter(|sprint| sprint["team_id"] == *team_id).nth(step).unwrap().clone()
}

async fn planning(ada: &Person<'_>, project: &Value) -> Value {
    ada.get(&format!("/projects/{}/planning", project["id"])).await
}

#[tokio::test]
async fn an_interval_gives_every_team_its_sprints() {
    let server = Server::new();
    let ada = server.set_up().await;
    let project = set_up(&ada).await;
    assert_eq!(project["is_safe_on"], true);
    assert_eq!(project["sprints"].as_array().unwrap().len(), 6);
    let last = sprint(&project, 1, 2);
    assert_eq!(last["name"], "PI 1 Innovation and Planning");
    // Ends on the Friday before the next interval would start.
    assert_eq!((&last["start_date"], &last["end_date"]), (&json!("2027-02-01"), &json!("2027-02-12")));
    assert_eq!(project["intervals"][0]["end_date"], "2027-02-12");

    // Moving and renaming take the sprints along, except names someone has chosen.
    let id = &project["intervals"][0]["id"];
    ada.call("PATCH", &format!("/sprints/{}", last["id"]), json!({ "name": "Tidy up", "capacity": 20 })).await;
    ada.call("PATCH", &format!("/intervals/{id}"), json!({ "name": "Spring", "start_date": "2027-01-11" })).await;
    let project = ada.get("/projects/WEB").await;
    assert_eq!(sprint(&project, 0, 0)["name"], "Spring Sprint 1");
    assert_eq!(sprint(&project, 0, 1)["start_date"], "2027-01-25");
    assert_eq!(
        (&sprint(&project, 1, 2)["name"], &sprint(&project, 1, 2)["capacity"]),
        (&json!("Tidy up"), &json!(20.0))
    );

    // A team added later can join in, and asking twice does no harm.
    let team = ada.call("POST", &format!("/projects/{}/teams", project["id"]), json!({ "name": "Late" })).await;
    for _ in 0..2 {
        ada.call("POST", &format!("/intervals/{id}/sprints"), json!({ "team_id": team["id"] })).await;
    }
    assert_eq!(ada.get("/projects/WEB").await["sprints"].as_array().unwrap().len(), 9);
}

#[tokio::test]
async fn an_interval_that_has_started_keeps_its_dates() {
    let server = Server::new();
    let ada = server.set_up().await;
    let project = set_up(&ada).await;
    let intervals = format!("/projects/{}/intervals", project["id"]);
    ada.refused("POST", &intervals, interval("PI 1", "2027-03-01"), StatusCode::CONFLICT, "already has that name")
        .await;
    ada.refused("POST", &intervals, interval("PI 2", ""), WRONG, "Choose the day").await;

    let path = format!("/intervals/{}", project["intervals"][0]["id"]);
    ada.call("POST", &format!("/sprints/{}/start", sprint(&project, 0, 0)["id"]), json!(null)).await;
    let moved = json!({ "name": "PI 1", "start_date": "2027-01-11" });
    ada.refused("PATCH", &path, moved, StatusCode::CONFLICT, "dates can't move").await;
    ada.call("PATCH", &path, json!({ "name": "PI One", "start_date": "2027-01-04" })).await;
    ada.refused("DELETE", &path, json!(null), StatusCode::CONFLICT, "can't be deleted").await;
}

#[tokio::test]
async fn a_features_interval_follows_its_sprint() {
    let server = Server::new();
    let ada = server.set_up().await;
    let project = set_up(&ada).await;
    let first = &project["intervals"][0]["id"];
    let path = format!("/projects/{}/intervals", project["id"]);
    let second = ada.call("POST", &path, interval("PI 2", "2027-02-15")).await["id"].clone();
    let feature = ada.item(&project, json!({ "title": "VPN", "type": "feature" })).await;
    let path = format!("/items/{}", feature["id"]);
    let target = sprint(&project, 1, 1);

    let item = ada.call("PATCH", &path, json!({ "sprint_id": target["id"] })).await;
    assert_eq!((&item["interval_id"], &item["team_id"]), (first, &target["team_id"]));
    // Taking it out of the sprint leaves it in the interval, still to be placed.
    let item = ada.call("PATCH", &path, json!({ "sprint_id": null })).await;
    assert_eq!(&item["interval_id"], first);
    ada.call("PATCH", &path, json!({ "sprint_id": target["id"] })).await;
    // Another interval can't use this one's sprint.
    let item = ada.call("PATCH", &path, json!({ "interval_id": second })).await;
    assert_eq!((&item["interval_id"], &item["sprint_id"]), (&second, &json!(null)));
    assert!(item["activity"].as_array().unwrap().iter().any(|entry| entry["new_value"] == "PI 2"));

    let story = ada.item(&project, json!({ "title": "Cable", "sprint_id": target["id"] })).await;
    assert_eq!(story["interval_id"], json!(null));
    ada.refused("PATCH", &format!("/items/{}", story["id"]), json!({ "interval_id": first }), WRONG, "Only features")
        .await;
    // It stops being a feature, so it gives up what only features have.
    assert_eq!(ada.call("PATCH", &path, json!({ "type": "epic" })).await["interval_id"], json!(null));

    ada.call("DELETE", &format!("/intervals/{first}"), json!(null)).await;
    assert_eq!(ada.get(&format!("/items/by-key/{}", story["key"].as_str().unwrap())).await["sprint_id"], json!(null));
}

#[tokio::test]
async fn features_are_ranked_by_weighted_shortest_job_first() {
    let server = Server::new();
    let ada = server.set_up().await;
    let project = set_up(&ada).await;
    let scored = async |title: &str, scores: [i64; 4]| {
        let [business_value, time_criticality, risk_reduction, job_size] = scores;
        let fields = json!({ "title": title, "type": "feature", "business_value": business_value,
            "time_criticality": time_criticality, "risk_reduction": risk_reduction, "job_size": job_size });
        ada.item(&project, fields).await["id"].clone()
    };
    let big = scored("Big", [13, 8, 5, 20]).await;
    let small = scored("Small", [5, 3, 2, 3]).await;
    let half = ada.item(&project, json!({ "title": "Half scored", "type": "feature", "job_size": 1 })).await;
    let features = planning(&ada, &project).await["features"].clone();
    assert_eq!([&features[0]["id"], &features[1]["id"], &features[2]["id"]], [&small, &big, &half["id"]]);
    assert_eq!(
        [&features[0]["wsjf"], &features[1]["wsjf"], &features[2]["wsjf"]],
        [&json!(3.3), &json!(1.3), &json!(null)]
    );
    ada.refused("PATCH", &format!("/items/{small}"), json!({ "job_size": 4 }), WRONG, "1, 2, 3, 5, 8, 13 or 20").await;
}

#[tokio::test]
async fn objectives_are_scored_by_members_and_only_seen_by_viewers() {
    let server = Server::new();
    let ada = server.set_up().await;
    let project = set_up(&ada).await;
    let path = format!("/intervals/{}/objectives", project["intervals"][0]["id"]);
    let team = &project["teams"][1]["id"];
    let objective =
        json!({ "team_id": team, "description": "Every site has a VPN", "is_committed": true, "planned_value": 8 });
    let id = ada.call("POST", &path, objective.clone()).await["id"].clone();
    let after =
        json!({ "description": "Every site has a VPN", "is_committed": false, "planned_value": 8, "actual_value": 0 });
    ada.call("PATCH", &format!("/objectives/{id}"), after).await;
    let saved = planning(&ada, &project).await["objectives"][0].clone();
    assert_eq!((&saved["is_committed"], &saved["actual_value"]), (&json!(false), &json!(0)));
    let too_high = json!({ "description": "x", "is_committed": true, "planned_value": 11 });
    ada.refused("PATCH", &format!("/objectives/{id}"), too_high, WRONG, "from 1 to 10").await;
    ada.refused("DELETE", &format!("/teams/{team}"), json!(null), StatusCode::CONFLICT, "objectives").await;

    ada.add_person("Vic", &project, "viewer").await;
    let vic = server.sign_in("vic@example.com").await;
    assert_eq!(planning(&vic, &project).await["objectives"].as_array().unwrap().len(), 1);
    let refused = StatusCode::FORBIDDEN;
    vic.refused("POST", &path, objective, refused, "member").await;
    vic.refused("DELETE", &format!("/objectives/{id}"), json!(null), refused, "member").await;
    vic.refused(
        "POST",
        &format!("/projects/{}/intervals", project["id"]),
        interval("PI 2", "2027-03-01"),
        refused,
        "member",
    )
    .await;

    // People outside the project can't tell it exists.
    ada.call("POST", "/users", json!({ "name": "Eve", "email": "eve@example.com", "password": common::PASSWORD }))
        .await;
    let eve = server.sign_in("eve@example.com").await;
    eve.refused(
        "GET",
        &format!("/projects/{}/planning", project["id"]),
        json!(null),
        StatusCode::NOT_FOUND,
        "not found",
    )
    .await;
}
