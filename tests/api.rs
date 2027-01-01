//! Tests that use the API the way the web interface does.

mod common;

use std::path::Path;
use std::time::Duration;

use axum::http::StatusCode;
use common::{Folder, PASSWORD, Server};
use project_hub::backup;
use serde_json::{Value, json};

fn state(project: &Value, name: &str) -> Value {
    let states = project["states"].as_array().unwrap();
    states.iter().find(|state| state["name"] == name).unwrap()["id"].clone()
}

fn titles(items: &Value) -> Vec<&str> {
    items.as_array().unwrap().iter().map(|item| item["title"].as_str().unwrap()).collect()
}

#[tokio::test]
async fn setup_works_once_and_everything_else_needs_a_sign_in() {
    let server = Server::new();
    let (status, _, _) = server.request("GET", "/home", "", vec![]).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    let ada = server.set_up().await;
    assert_eq!(ada.get("/me").await["name"], "Ada");
    ada.refused(
        "POST",
        "/setup",
        json!({ "name": "Eve", "email": "eve@example.com", "password": PASSWORD }),
        StatusCode::CONFLICT,
        "already been set up",
    )
    .await;

    ada.call("POST", "/logout", json!(null)).await;
    ada.refused("GET", "/me", json!(null), StatusCode::UNAUTHORIZED, "sign in").await;
}

#[tokio::test]
async fn repeated_wrong_passwords_are_blocked() {
    let server = Server::new();
    server.set_up().await;
    let guess = json!({ "email": "ada@example.com", "password": "wrong" }).to_string().into_bytes();
    for _ in 0..10 {
        let (status, _, _) = server.request("POST", "/login", "", guess.clone()).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
    }
    let (status, _, _) = server.request("POST", "/login", "", guess).await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
}

#[tokio::test]
async fn changing_a_password_signs_out_other_devices() {
    let server = Server::new();
    let laptop = server.set_up().await;
    let phone = server.sign_in("ada@example.com").await;
    laptop
        .refused(
            "POST",
            "/me/password",
            json!({ "current": "wrong", "new": "another long one" }),
            StatusCode::UNPROCESSABLE_ENTITY,
            "current password",
        )
        .await;
    laptop.call("POST", "/me/password", json!({ "current": PASSWORD, "new": "another long one" })).await;
    phone.refused("GET", "/me", json!(null), StatusCode::UNAUTHORIZED, "sign in").await;
}

#[tokio::test]
async fn roles_limit_what_people_can_do() {
    let server = Server::new();
    let ada = server.set_up().await;
    let project = ada.project("WEB").await;
    let other = ada.project("SECRET").await;
    let item = ada.item(&project, json!({ "title": "First" })).await;
    ada.add_person("Vic", &project, "viewer").await;
    ada.add_person("Mel", &project, "member").await;
    let vic = server.sign_in("vic@example.com").await;
    let mel = server.sign_in("mel@example.com").await;
    let items = format!("/projects/{}/items", project["id"]);
    let one = format!("/items/{}", item["id"]);

    // Viewers can look but not change anything.
    assert_eq!(titles(&vic.get(&items).await), ["First"]);
    vic.refused("POST", &items, json!({ "title": "x" }), StatusCode::FORBIDDEN, "member").await;
    vic.refused("PATCH", &one, json!({ "title": "x" }), StatusCode::FORBIDDEN, "member").await;
    vic.refused("POST", &format!("{one}/comments"), json!({ "body": "x" }), StatusCode::FORBIDDEN, "member").await;

    // Members can work on items, but not delete them or change settings.
    mel.call("PATCH", &one, json!({ "title": "Renamed" })).await;
    mel.refused("DELETE", &one, json!(null), StatusCode::FORBIDDEN, "admin").await;
    let states = format!("/projects/{}/states", project["id"]);
    mel.refused("POST", &states, json!({ "name": "x", "category": "todo" }), StatusCode::FORBIDDEN, "admin").await;
    mel.refused("GET", "/admin/backup", json!(null), StatusCode::FORBIDDEN, "administrator").await;
    mel.refused(
        "POST",
        "/users",
        json!({ "name": "x", "email": "x@x", "password": PASSWORD }),
        StatusCode::FORBIDDEN,
        "",
    )
    .await;

    // A project someone isn't in looks as if it doesn't exist.
    let hidden = ada.item(&other, json!({ "title": "Hidden" })).await;
    mel.refused("GET", "/projects/SECRET", json!(null), StatusCode::NOT_FOUND, "not found").await;
    mel.refused("GET", "/items/by-key/SECRET-1", json!(null), StatusCode::NOT_FOUND, "not found").await;
    mel.refused("PATCH", &format!("/items/{}", hidden["id"]), json!({ "title": "x" }), StatusCode::NOT_FOUND, "").await;
    assert_eq!(mel.get("/projects").await.as_array().unwrap().len(), 1);
    assert!(!mel.get("/home").await.to_string().contains("Hidden"));
    assert!(!mel.get("/users").await.to_string().contains("ada@example.com"));
}

#[tokio::test]
async fn deactivated_people_are_signed_out() {
    let server = Server::new();
    let ada = server.set_up().await;
    let project = ada.project("WEB").await;
    let id = ada.add_person("Mel", &project, "member").await;
    let mel = server.sign_in("mel@example.com").await;
    ada.call("PATCH", &format!("/users/{id}"), json!({ "is_active": false })).await;
    mel.refused("GET", "/me", json!(null), StatusCode::UNAUTHORIZED, "sign in").await;
    ada.refused("PATCH", "/users/1", json!({ "is_admin": false }), StatusCode::UNPROCESSABLE_ENTITY, "your own").await;
}

#[tokio::test]
async fn work_items_have_keys_and_a_readable_history() {
    let server = Server::new();
    let ada = server.set_up().await;
    let project = ada.project("WEB").await;
    ada.item(&project, json!({ "title": "One" })).await;
    let item = ada.item(&project, json!({ "title": "Two", "type": "bug", "points": 3 })).await;
    assert_eq!(item["key"], "WEB-2");
    assert_eq!(item["points"], 3.0);

    let path = format!("/items/{}", item["id"]);
    let done = state(&project, "Done");
    let changed = ada.call("PATCH", &path, json!({ "state_id": done, "points": 3, "assignee_id": 1 })).await;
    let history = changed["activity"].as_array().unwrap();
    // Setting the same points again isn't a change, so there are three entries: two changes and "created".
    assert_eq!(history.len(), 3);
    let moved = history.iter().find(|entry| entry["field"] == "state_id").unwrap();
    assert_eq!((&moved["old_value"], &moved["new_value"]), (&json!("Backlog"), &json!("Done")));

    ada.refused("PATCH", &path, json!({ "rank": 1 }), StatusCode::UNPROCESSABLE_ENTITY, "no field").await;
    ada.refused("PATCH", &path, json!({ "id = 9 --": 1 }), StatusCode::UNPROCESSABLE_ENTITY, "no field").await;
    let dates = json!({ "start_date": "2027-02-02", "due_date": "2027-02-01" });
    ada.refused("PATCH", &path, dates, StatusCode::UNPROCESSABLE_ENTITY, "before").await;
    // A refused change leaves nothing behind.
    assert_eq!(ada.get("/items/by-key/web-2").await["start_date"], json!(null));
}

#[tokio::test]
async fn parents_must_be_a_higher_level() {
    let server = Server::new();
    let ada = server.set_up().await;
    let project = ada.project("WEB").await;
    let epic = ada.item(&project, json!({ "title": "Epic", "type": "epic" })).await;
    let feature = ada.item(&project, json!({ "title": "Feature", "type": "feature", "parent_id": epic["id"] })).await;
    let story = ada.item(&project, json!({ "title": "Story", "parent_id": feature["id"] })).await;
    let wrong = StatusCode::UNPROCESSABLE_ENTITY;
    let feature_path = format!("/items/{}", feature["id"]);
    ada.refused("PATCH", &format!("/items/{}", epic["id"]), json!({ "parent_id": story["id"] }), wrong, "inside").await;
    ada.refused("PATCH", &feature_path, json!({ "parent_id": feature["id"] }), wrong, "inside").await;
    ada.refused("PATCH", &feature_path, json!({ "type": "task" }), wrong, "holds").await;

    let other = ada.project("OTHER").await;
    let elsewhere = ada.item(&other, json!({ "title": "Elsewhere", "type": "epic" })).await;
    let story_path = format!("/items/{}", story["id"]);
    ada.refused("PATCH", &story_path, json!({ "parent_id": elsewhere["id"] }), wrong, "isn't available").await;
    ada.refused("PATCH", &story_path, json!({ "state_id": state(&other, "Done") }), wrong, "isn't available").await;
}

#[tokio::test]
async fn dragging_keeps_the_order_people_chose() {
    let server = Server::new();
    let ada = server.set_up().await;
    let project = ada.project("WEB").await;
    let mut ids = Vec::new();
    for title in ["A", "B", "C"] {
        ids.push(ada.item(&project, json!({ "title": title })).await["id"].clone());
    }
    let items = format!("/projects/{}/items", project["id"]);
    ada.call("POST", &format!("/items/{}/move", ids[2]), json!({ "before_id": ids[0] })).await;
    assert_eq!(titles(&ada.get(&items).await), ["C", "A", "B"]);
    ada.call("POST", &format!("/items/{}/move", ids[2]), json!({ "before_id": null })).await;
    assert_eq!(titles(&ada.get(&items).await), ["A", "B", "C"]);

    // Swap two cards into the same gap until the space runs out and the ranks are respread.
    for turn in 0..120 {
        let (moving, before) = if turn % 2 == 0 { (1, 0) } else { (0, 1) };
        ada.call("POST", &format!("/items/{}/move", ids[moving]), json!({ "before_id": ids[before] })).await;
        let expected = if turn % 2 == 0 { ["B", "A", "C"] } else { ["A", "B", "C"] };
        assert_eq!(titles(&ada.get(&items).await), expected, "after move {turn}");
    }
}

#[tokio::test]
async fn search_finds_titles_descriptions_and_keys() {
    let server = Server::new();
    let ada = server.set_up().await;
    let project = ada.project("WEB").await;
    ada.item(&project, json!({ "title": "Fit 100% of racks" })).await;
    ada.item(&project, json!({ "title": "Other", "description": "Install the Firewall" })).await;
    let search = |q: &str| format!("/projects/{}/items?q={q}", project["id"]);
    assert_eq!(titles(&ada.get(&search("100%25")).await), ["Fit 100% of racks"]);
    assert_eq!(titles(&ada.get(&search("firewall")).await), ["Other"]);
    assert_eq!(titles(&ada.get(&search("web-2")).await), ["Other"]);
    assert_eq!(titles(&ada.get(&search("_")).await).len(), 0);
}

#[tokio::test]
async fn a_sprint_runs_from_start_to_finish() {
    let server = Server::new();
    let ada = server.set_up().await;
    let project = ada.project("WEB").await;
    let sprints = format!("/projects/{}/sprints", project["id"]);
    let first = ada.call("POST", &sprints, json!({ "name": "Sprint 1" })).await["id"].clone();
    let second = ada.call("POST", &sprints, json!({ "name": "Sprint 2" })).await["id"].clone();
    let first_path = format!("/sprints/{first}");

    let wrong = StatusCode::UNPROCESSABLE_ENTITY;
    ada.refused("POST", &format!("{first_path}/start"), json!(null), wrong, "start and an end date").await;
    let dates = json!({ "start_date": "2027-01-04", "end_date": "2027-01-15" });
    ada.call("PATCH", &first_path, dates.clone()).await;
    ada.call("PATCH", &format!("/sprints/{second}"), dates).await;

    let a = ada.item(&project, json!({ "title": "A", "points": 5, "sprint_id": first })).await;
    let b = ada.item(&project, json!({ "title": "B", "points": 3, "sprint_id": first })).await;
    ada.item(
        &project,
        json!({ "title": "Dropped", "points": 8, "sprint_id": first, "state_id": state(&project, "Cancelled") }),
    )
    .await;
    ada.call("POST", &format!("{first_path}/start"), json!(null)).await;
    ada.refused("POST", &format!("/sprints/{second}/start"), json!(null), StatusCode::CONFLICT, "already has").await;
    ada.refused("DELETE", &first_path, json!(null), StatusCode::CONFLICT, "hasn't started").await;

    ada.call("PATCH", &format!("/items/{}", a["id"]), json!({ "state_id": state(&project, "Done") })).await;
    assert_eq!(ada.call("POST", &format!("{first_path}/complete"), json!({ "move_to": second })).await["moved"], 1);

    // The burndown remembers B, even though it has moved to the next sprint.
    let burndown = ada.get(&format!("{first_path}/burndown")).await;
    let day = &burndown["days"][0];
    assert_eq!((&day["total_points"], &day["done_points"]), (&json!(8.0), &json!(5.0)));
    assert_eq!((&day["total_items"], &day["done_items"]), (&json!(2), &json!(1)));
    let b_path = format!("/items/{}", b["id"]);
    assert_eq!(ada.get("/items/by-key/WEB-2").await["sprint_id"], second);
    ada.refused("PATCH", &b_path, json!({ "sprint_id": first }), wrong, "hasn't finished").await;
}

#[tokio::test]
async fn sprints_and_teams_stay_in_step() {
    let server = Server::new();
    let ada = server.set_up().await;
    let project = ada.project("WEB").await;
    let team =
        ada.call("POST", &format!("/projects/{}/teams", project["id"]), json!({ "name": "Two" })).await["id"].clone();
    let sprints = format!("/projects/{}/sprints", project["id"]);
    let sprint = ada.call("POST", &sprints, json!({ "name": "S", "team_id": team })).await["id"].clone();
    let item = ada.item(&project, json!({ "title": "A", "sprint_id": sprint })).await;
    assert_eq!(item["team_id"], team);
    let first_team = &project["teams"][0]["id"];
    let moved = ada.call("PATCH", &format!("/items/{}", item["id"]), json!({ "team_id": first_team })).await;
    assert_eq!(moved["sprint_id"], json!(null));
    ada.refused("DELETE", &format!("/teams/{team}"), json!(null), StatusCode::CONFLICT, "another team").await;
}

#[tokio::test]
async fn columns_can_be_added_moved_and_removed_safely() {
    let server = Server::new();
    let ada = server.set_up().await;
    let project = ada.project("WEB").await;
    let states = format!("/projects/{}/states", project["id"]);
    let review = ada.call("POST", &states, json!({ "name": "Review", "category": "in_progress" })).await["id"].clone();
    let names = async || -> Vec<String> {
        let project = ada.get("/projects/WEB").await;
        project["states"].as_array().unwrap().iter().map(|s| s["name"].as_str().unwrap().to_owned()).collect()
    };
    assert_eq!(names().await, ["Backlog", "To do", "In progress", "Review", "Done", "Cancelled"]);
    ada.call("PATCH", &format!("/states/{review}"), json!({ "position": 1 })).await;
    assert_eq!(names().await[1], "Review");

    ada.item(&project, json!({ "title": "A", "state_id": review })).await;
    ada.refused("DELETE", &format!("/states/{review}"), json!(null), StatusCode::CONFLICT, "Move the work items").await;
    let done = format!("/states/{}", state(&project, "Done"));
    ada.refused("DELETE", &done, json!(null), StatusCode::UNPROCESSABLE_ENTITY, "one done column").await;
    ada.refused("POST", &states, json!({ "name": "Review", "category": "todo" }), StatusCode::CONFLICT, "in use").await;
}

#[tokio::test]
async fn columns_can_have_a_limit_that_never_blocks_work() {
    let server = Server::new();
    let ada = server.set_up().await;
    let project = ada.project("WEB").await;
    ada.add_person("Grace", &project, "member").await;
    let doing = state(&project, "In progress");
    let column = format!("/states/{doing}");
    let limit = async || state_limit(&ada.get("/projects/WEB").await, "In progress");
    assert_eq!(limit().await, json!(null));

    ada.call("PATCH", &column, json!({ "wip_limit": 1 })).await;
    assert_eq!(limit().await, 1);
    // Other changes leave it alone.
    ada.call("PATCH", &column, json!({ "position": 1 })).await;
    assert_eq!(limit().await, 1);
    for title in ["A", "B"] {
        let item = ada.item(&project, json!({ "title": title, "state_id": doing })).await;
        assert_eq!(item["state_id"], doing);
    }

    let wrong = StatusCode::UNPROCESSABLE_ENTITY;
    for number in [-1, 1000] {
        ada.refused("PATCH", &column, json!({ "wip_limit": number }), wrong, "from 1 to 999").await;
    }
    let grace = server.sign_in("grace@example.com").await;
    grace.refused("PATCH", &column, json!({ "wip_limit": 5 }), StatusCode::FORBIDDEN, "").await;
    ada.call("PATCH", &column, json!({ "wip_limit": 0 })).await;
    assert_eq!(limit().await, json!(null));
}

fn state_limit(project: &Value, name: &str) -> Value {
    let states = project["states"].as_array().unwrap();
    states.iter().find(|state| state["name"] == name).unwrap()["wip_limit"].clone()
}

#[tokio::test]
async fn a_project_always_keeps_an_admin() {
    let server = Server::new();
    let ada = server.set_up().await;
    let project = ada.project("WEB").await;
    let me = format!("/projects/{}/members/1", project["id"]);
    ada.refused("DELETE", &me, json!(null), StatusCode::UNPROCESSABLE_ENTITY, "one admin").await;
    ada.refused("PUT", &me, json!({ "role": "viewer" }), StatusCode::UNPROCESSABLE_ENTITY, "one admin").await;
}

#[tokio::test]
async fn comments_belong_to_their_author() {
    let server = Server::new();
    let ada = server.set_up().await;
    let project = ada.project("WEB").await;
    let item = ada.item(&project, json!({ "title": "A" })).await;
    ada.add_person("Mel", &project, "member").await;
    let mel = server.sign_in("mel@example.com").await;
    let id = ada.call("POST", &format!("/items/{}/comments", item["id"]), json!({ "body": "Hi" })).await["id"].clone();
    let path = format!("/comments/{id}");
    mel.refused("PATCH", &path, json!({ "body": "x" }), StatusCode::FORBIDDEN, "your own").await;
    mel.refused("DELETE", &path, json!(null), StatusCode::FORBIDDEN, "wrote").await;
    ada.call("PATCH", &path, json!({ "body": "Hello" })).await;
    let comment = &ada.get("/items/by-key/WEB-1").await["comments"][0];
    assert_eq!(comment["body"], "Hello");
    assert!(comment["edited_at"].is_string());
}

fn stored_files(folder: &Path) -> usize {
    std::fs::read_dir(folder.join("files")).unwrap().count()
}

#[tokio::test]
async fn a_backup_brings_everything_back_except_sessions() {
    let server = Server::new();
    let ada = server.set_up().await;
    let project = ada.project("WEB").await;
    let item = ada.item(&project, json!({ "title": "Keep me" })).await;
    let upload = format!("/items/{}/attachments?name=..%2Fplan%20%C3%A9.txt", item["id"]);
    let (status, _, _) = server.request("POST", &upload, &ada.cookie, b"file content".to_vec()).await;
    assert_eq!(status, StatusCode::OK);

    let (status, _, archive) = server.request("GET", "/admin/backup", &ada.cookie, vec![]).await;
    assert_eq!(status, StatusCode::OK);
    let file = server.folder.0.join("saved.tar");
    std::fs::write(&file, archive).unwrap();

    assert!(backup::restore(&file, &server.folder.0).is_err(), "must not overwrite existing data");
    let elsewhere = Folder::new();
    backup::restore(&file, &elsewhere.0).unwrap();
    let restored = Server::open(elsewhere);
    assert_eq!(restored.request("GET", "/me", &ada.cookie, vec![]).await.0, StatusCode::UNAUTHORIZED);
    let ada_again = restored.sign_in("ada@example.com").await;
    let item = ada_again.get("/items/by-key/WEB-1").await;
    assert_eq!(item["title"], "Keep me");
    let download = format!("/attachments/{}", item["attachments"][0]["id"]);
    let (_, _, content) = restored.request("GET", &download, &ada_again.cookie, vec![]).await;
    assert_eq!(content, b"file content");

    // Deleting the work item for good deletes its file too. Until then, both are in the bin.
    assert_eq!(stored_files(&restored.folder.0), 1);
    ada_again.call("DELETE", &format!("/items/{}", item["id"]), json!(null)).await;
    assert_eq!(stored_files(&restored.folder.0), 1);
    ada_again.call("DELETE", &format!("/bin/item/{}", item["id"]), json!(null)).await;
    assert_eq!(stored_files(&restored.folder.0), 0);
    drop(restored.app);
}

#[test]
fn a_crafted_backup_cannot_write_outside_the_data_folder() {
    let folder = Folder::new();
    std::fs::create_dir_all(&folder.0).unwrap();
    let file = folder.0.join("bad.tar");
    let mut header = tar::Header::new_gnu();
    header.as_gnu_mut().unwrap().name[..15].copy_from_slice(b"../../escape.db");
    header.set_size(1);
    header.set_cksum();
    let mut archive = tar::Builder::new(std::fs::File::create(&file).unwrap());
    archive.append(&header, &b"x"[..]).unwrap();
    archive.finish().unwrap();
    let problem = backup::restore(&file, &folder.0.join("data")).unwrap_err().to_string();
    assert!(problem.contains("not a Project Hub backup"), "{problem}");
}

/// A save can wait seconds for a slow disk. That must not hold up people who are only looking.
#[tokio::test]
async fn pages_load_while_a_save_waits_for_the_disk() {
    let server = Server::new();
    let ada = server.set_up().await;
    let app = server.app.clone();
    let (started, wait_for_start) = std::sync::mpsc::channel();
    let slow_disk = std::thread::spawn(move || {
        let _busy = app.db();
        started.send(()).unwrap();
        std::thread::sleep(Duration::from_secs(2));
    });
    wait_for_start.recv().unwrap();

    let save = ada.call("POST", "/projects", json!({ "name": "Website", "key": "WEB" }));
    let look = async {
        let projects = ada.get("/projects").await;
        assert!(!slow_disk.is_finished(), "loading a page waited for the save");
        assert_eq!(projects, json!([]));
    };
    tokio::join!(save, look);
    assert_eq!(ada.get("/projects").await[0]["key"], "WEB");
}

#[tokio::test]
async fn only_real_pictures_are_shown_in_pages() {
    let server = Server::new();
    let ada = server.set_up().await;
    let project = ada.project("WEB").await;
    let item = ada.item(&project, json!({ "title": "Broken page" })).await;
    ada.add_person("Mel", &project, "viewer").await;
    let mel = server.sign_in("mel@example.com").await;
    let other = ada.project("OPS").await;
    ada.add_person("Sam", &other, "admin").await;
    let sam = server.sign_in("sam@example.com").await;

    let png = b"\x89PNG\r\n\x1a\nrest".to_vec();
    let svg = b"<svg xmlns=\"http://www.w3.org/2000/svg\"><script/></svg>".to_vec();
    let mut addresses = vec![];
    for (name, content) in [("a.png", png.clone()), ("b.png", svg), ("c.png", vec![])] {
        let path = format!("/items/{}/attachments?name={name}", item["id"]);
        let (status, _, body) = server.request("POST", &path, &ada.cookie, content).await;
        assert_eq!(status, StatusCode::OK);
        let id = serde_json::from_slice::<serde_json::Value>(&body).unwrap()["id"].clone();
        addresses.push(format!("/attachments/{id}/picture"));
    }
    let (status, _, content) = server.request("GET", &addresses[0], &mel.cookie, vec![]).await;
    assert_eq!((status, content), (StatusCode::OK, png));
    for address in &addresses[1..] {
        assert_eq!(server.request("GET", address, &ada.cookie, vec![]).await.0, StatusCode::NOT_FOUND);
    }
    assert_ne!(server.request("GET", &addresses[0], &sam.cookie, vec![]).await.0, StatusCode::OK);
    assert_eq!(server.request("GET", &addresses[0], "", vec![]).await.0, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn pages_hold_files_of_their_own() {
    let server = Server::new();
    let ada = server.set_up().await;
    let project = ada.project("WEB").await;
    let new_page = json!({ "title": "Rack plan" });
    let page = ada.call("POST", &format!("/projects/{}/pages", project["id"]), new_page).await;
    let address = format!("/pages/{}", page["id"]);
    ada.add_person("Mel", &project, "viewer").await;
    let mel = server.sign_in("mel@example.com").await;
    ada.add_person("Bo", &project, "member").await;
    let bo = server.sign_in("bo@example.com").await;
    let other = ada.project("OPS").await;
    ada.add_person("Sam", &other, "admin").await;
    let sam = server.sign_in("sam@example.com").await;

    let png = b"\x89PNG\r\n\x1a\nrest".to_vec();
    let upload = format!("{address}/attachments?name=rack.png");
    for (person, expected) in [(&mel, StatusCode::FORBIDDEN), (&sam, StatusCode::NOT_FOUND)] {
        assert_eq!(server.request("POST", &upload, &person.cookie, png.clone()).await.0, expected);
    }
    assert_eq!(stored_files(&server.folder.0), 0);
    for _ in 0..2 {
        assert_eq!(server.request("POST", &upload, &ada.cookie, png.clone()).await.0, StatusCode::OK);
    }

    let files = ada.get(&address).await["attachments"].clone();
    assert_eq!((&files[0]["name"], &files[0]["user_name"]), (&json!("rack.png"), &json!("Ada")));
    let picture = format!("/attachments/{}/picture", files[0]["id"]);
    assert_eq!(server.request("GET", &picture, &mel.cookie, vec![]).await.2, png);
    assert_ne!(server.request("GET", &picture, &sam.cookie, vec![]).await.0, StatusCode::OK);

    // Backups include them.
    let (_, _, archive) = server.request("GET", "/admin/backup", &ada.cookie, vec![]).await;
    let file = server.folder.0.join("saved.tar");
    std::fs::write(&file, archive).unwrap();
    let elsewhere = Folder::new();
    backup::restore(&file, &elsewhere.0).unwrap();
    assert_eq!(stored_files(&elsewhere.0), 2);

    // A deleted file's number is never used again, because old versions of the page still have it.
    let last = format!("/attachments/{}", files[1]["id"]);
    bo.refused("DELETE", &last, json!(null), StatusCode::FORBIDDEN, "Only the person who added").await;
    ada.call("DELETE", &last, json!(null)).await;
    let (_, _, body) = server.request("POST", &upload, &ada.cookie, png).await;
    let newest: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert!(newest["id"].as_i64() > files[1]["id"].as_i64());

    ada.call("DELETE", &address, json!(null)).await;
    ada.call("DELETE", &format!("/bin/page/{}", page["id"]), json!(null)).await;
    assert_eq!(stored_files(&server.folder.0), 0);
}
