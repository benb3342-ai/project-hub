//! Tests for the bin and nightly backups.

mod common;

use std::collections::BTreeSet;

use axum::http::StatusCode;
use chrono::{Duration, Utc};
use common::{Folder, Person, Server};
use project_hub::{api::bin, backup, nightly};
use serde_json::{Value, json};

const NONE: Value = Value::Null;

async fn titles(person: &Person<'_>, project: &Value) -> Vec<String> {
    let bin = person.get(&format!("/projects/{}/bin", project["id"])).await;
    bin.as_array().unwrap().iter().map(|thing| thing["title"].as_str().unwrap().to_owned()).collect()
}

fn count(list: &Value) -> usize {
    list.as_array().unwrap().len()
}

#[tokio::test]
async fn a_deleted_work_item_disappears_and_comes_back_whole() {
    let server = Server::new();
    let ada = server.set_up().await;
    let project = ada.project("WEB").await;
    let p = format!("/projects/{}", project["id"]);
    ada.add_person("Mel", &project, "member").await;
    let mel = server.sign_in("mel@example.com").await;
    let mel_id = ada.get("/projects/WEB").await["members"][1]["id"].clone();

    let story =
        ada.item(&project, json!({ "title": "Fit racks", "due_date": "2027-02-01", "assignee_id": mel_id })).await;
    let child = ada.item(&project, json!({ "title": "Unpack", "type": "task", "parent_id": story["id"] })).await;
    let later = ada.item(&project, json!({ "title": "Power on" })).await;
    let path = format!("/items/{}", story["id"]);
    ada.call("POST", &format!("{path}/comments"), json!({ "body": "Racks are here" })).await;
    ada.call("PUT", &format!("/items/{}/waits-for/{}", later["id"], story["id"]), NONE).await;
    ada.call("POST", &format!("{p}/pages"), json!({ "title": "Plan", "body": "WEB-1" })).await;
    let upload = format!("{path}/attachments?name=a.txt");
    assert_eq!(server.request("POST", &upload, &ada.cookie, b"hello".to_vec()).await.0, StatusCode::OK);
    assert_ne!(mel.get("/notifications/count").await["unread"], 0);

    ada.call("DELETE", &path, NONE).await;

    // Nothing anywhere mentions it.
    for (method, place) in [
        ("GET", "/items/by-key/WEB-1".to_owned()),
        ("PATCH", path.clone()),
        ("DELETE", path.clone()),
        ("POST", format!("{path}/restore")),
        ("GET", "/attachments/1".to_owned()),
        ("DELETE", "/comments/1".to_owned()),
    ] {
        assert_eq!(ada.try_call(method, &place, json!({})).await.0, StatusCode::NOT_FOUND, "{method} {place}");
    }
    assert_eq!(count(&ada.get(&format!("{p}/items")).await), 2);
    assert_eq!(ada.get("/items/by-key/WEB-2").await["parent_id"], NONE);
    assert_eq!(count(&ada.get("/items/by-key/WEB-3").await["waits_for"]), 0);
    assert_eq!(count(&ada.get(&format!("{p}/timeline")).await["dependencies"]), 0);
    let found = ada.get("/search?q=racks").await;
    assert_eq!((count(&found["items"]), count(&found["comments"])), (0, 0));
    assert_eq!(mel.get("/notifications/count").await["unread"], 0);
    assert_eq!(count(&mel.get("/notifications").await), 0);
    assert_eq!(count(&mel.get("/home").await["assigned"]), 0);
    assert!(!ada.get("/home").await["activity"].to_string().contains("WEB-1\""));
    let parent = json!({ "parent_id": story["id"] });
    ada.refused("PATCH", &format!("/items/{}", child["id"]), parent, StatusCode::UNPROCESSABLE_ENTITY, "parent").await;

    // Only admins see it in the bin, and can bring it back.
    let bin = ada.get(&format!("{p}/bin")).await;
    assert_eq!((&bin[0]["key"], &bin[0]["deleted_by_name"]), (&json!("WEB-1"), &json!("Ada")));
    assert!(titles(&mel, &project).await.is_empty());
    let restore = format!("/bin/item/{}/restore", story["id"]);
    mel.refused("POST", &restore, NONE, StatusCode::FORBIDDEN, "admin").await;
    ada.call("POST", &restore, NONE).await;
    ada.refused("POST", &restore, NONE, StatusCode::NOT_FOUND, "bin").await;

    let back = ada.get("/items/by-key/WEB-1").await;
    for list in ["comments", "attachments", "blocks", "pages"] {
        assert_eq!(count(&back[list]), 1, "{list}");
    }
    assert_eq!(back["activity"][0]["field"], "restored");
    assert_eq!(ada.get("/items/by-key/WEB-2").await["parent_id"], story["id"]);
    assert_ne!(mel.get("/notifications/count").await["unread"], 0);
}

#[tokio::test]
async fn restored_work_fits_into_a_project_that_has_moved_on() {
    let server = Server::new();
    let ada = server.set_up().await;
    let project = ada.project("WEB").await;
    let p = format!("/projects/{}", project["id"]);
    let team = ada.call("POST", &format!("{p}/teams"), json!({ "name": "Second" })).await;
    let column = ada.call("POST", &format!("{p}/states"), json!({ "name": "Review", "category": "in_progress" })).await;
    let sprint = json!({ "name": "S1", "start_date": "2027-01-04", "end_date": "2027-01-15" });
    let sprint = ada.call("POST", &format!("{p}/sprints"), sprint).await;
    ada.call("POST", &format!("/sprints/{}/start", sprint["id"]), NONE).await;

    let in_sprint = ada.item(&project, json!({ "title": "A", "sprint_id": sprint["id"] })).await;
    let elsewhere = ada.item(&project, json!({ "title": "B", "team_id": team["id"], "state_id": column["id"] })).await;
    let parent = ada.item(&project, json!({ "title": "C" })).await;
    let child = ada.item(&project, json!({ "title": "D", "type": "task", "parent_id": parent["id"] })).await;
    for item in [&in_sprint, &elsewhere, &parent] {
        ada.call("DELETE", &format!("/items/{}", item["id"]), NONE).await;
    }
    // The running sprint no longer counts it.
    let days = ada.get(&format!("/sprints/{}/burndown", sprint["id"])).await["days"].clone();
    assert_eq!(days[0]["total_items"], 0);

    // Meanwhile the sprint ends, its column and team go, and the child becomes too big for its parent.
    ada.call("POST", &format!("/sprints/{}/complete", sprint["id"]), json!({ "move_to": null })).await;
    ada.call("DELETE", &format!("/states/{}", column["id"]), NONE).await;
    ada.call("DELETE", &format!("/teams/{}", team["id"]), NONE).await;
    ada.call("PATCH", &format!("/items/{}", child["id"]), json!({ "type": "epic" })).await;
    for item in [&in_sprint, &elsewhere, &parent] {
        ada.call("POST", &format!("/bin/item/{}/restore", item["id"]), NONE).await;
    }

    assert_eq!(ada.get("/items/by-key/WEB-1").await["sprint_id"], NONE);
    let project = ada.get("/projects/WEB").await;
    let moved = ada.get("/items/by-key/WEB-2").await;
    assert_eq!(moved["team_id"], project["teams"][0]["id"]);
    let states = project["states"].as_array().unwrap();
    assert_eq!(states.iter().find(|state| state["id"] == moved["state_id"]).unwrap()["category"], "in_progress");
    assert_eq!(ada.get("/items/by-key/WEB-4").await["parent_id"], NONE);
}

#[tokio::test]
async fn pages_keep_their_place_in_the_tree() {
    let server = Server::new();
    let ada = server.set_up().await;
    let project = ada.project("WEB").await;
    let pages = format!("/projects/{}/pages", project["id"]);
    let add = async |title: &str, parent: &Value| {
        ada.call("POST", &pages, json!({ "title": title, "parent_id": parent })).await["id"].clone()
    };
    let save = async |id: &Value, version: i64, parent: &Value| {
        let page = json!({ "title": "Saved", "body": "", "version": version, "parent_id": parent });
        ada.call("PATCH", &format!("/pages/{id}"), page).await;
    };
    let parent_of = async |id: &Value| ada.get(&format!("/pages/{id}")).await["parent_id"].clone();
    let top = add("Top", &NONE).await;
    let middle = add("Middle", &top).await;
    let bottom = add("Bottom", &middle).await;

    ada.call("DELETE", &format!("/pages/{middle}"), NONE).await;
    assert_eq!(parent_of(&bottom).await, NONE);
    assert_eq!(count(&ada.get(&pages).await), 2);
    // Editing the page underneath, which looks as if it is at the top level, doesn't lose its place.
    save(&bottom, 1, &NONE).await;
    ada.call("POST", &format!("/bin/page/{middle}/restore"), NONE).await;
    assert_eq!(parent_of(&bottom).await, middle);

    // If its old parent has been put beneath it, a restored page goes to the top level.
    ada.call("DELETE", &format!("/pages/{middle}"), NONE).await;
    save(&top, 1, &bottom).await;
    ada.call("POST", &format!("/bin/page/{middle}/restore"), NONE).await;
    assert_eq!((parent_of(&middle).await, parent_of(&bottom).await), (NONE, middle));
    assert_eq!(parent_of(&top).await, bottom);
}

#[tokio::test]
async fn people_restore_their_own_comments() {
    let server = Server::new();
    let ada = server.set_up().await;
    let project = ada.project("WEB").await;
    let item = ada.item(&project, json!({ "title": "A" })).await;
    for (name, role) in [("Mel", "member"), ("Vic", "viewer")] {
        ada.add_person(name, &project, role).await;
    }
    let (mel, vic) = (server.sign_in("mel@example.com").await, server.sign_in("vic@example.com").await);
    let comments = format!("/items/{}/comments", item["id"]);
    let hers = mel.call("POST", &comments, json!({ "body": "Mine @Ada" })).await["id"].clone();
    let other = ada.call("POST", &comments, json!({ "body": "Not hers" })).await["id"].clone();
    let unread = ada.get("/notifications/count").await;
    mel.call("DELETE", &format!("/comments/{hers}"), NONE).await;
    ada.call("DELETE", &format!("/comments/{other}"), NONE).await;
    assert_ne!(ada.get("/notifications/count").await, unread, "news of a deleted comment goes too");

    assert_eq!(titles(&mel, &project).await, ["Mine @Ada"]);
    assert_eq!(titles(&ada, &project).await.len(), 2);
    let bin = format!("/projects/{}/bin", project["id"]);
    vic.refused("GET", &bin, NONE, StatusCode::FORBIDDEN, "member").await;
    mel.refused("POST", &format!("/bin/comment/{other}/restore"), NONE, StatusCode::FORBIDDEN, "admin").await;
    mel.refused("DELETE", &format!("/bin/comment/{other}"), NONE, StatusCode::FORBIDDEN, "admin").await;
    mel.call("POST", &format!("/bin/comment/{hers}/restore"), NONE).await;
    let shown = ada.get("/items/by-key/WEB-1").await["comments"].clone();
    assert_eq!((count(&shown), &shown[0]["body"]), (1, &json!("Mine @Ada")));
    ada.refused("POST", "/bin/project/1/restore", NONE, StatusCode::NOT_FOUND, "kind").await;
}

#[tokio::test]
async fn estimates_go_to_the_bin_too() {
    let server = Server::new();
    let ada = server.set_up().await;
    let project = ada.project("WEB").await;
    let estimates = format!("/projects/{}/estimates", project["id"]);
    let id = ada.call("POST", &estimates, json!({ "name": "Racks" })).await["id"].clone();
    let path = format!("/estimates/{id}");
    ada.call("POST", &format!("{path}/lines"), json!({ "task": "Fit", "quantity": 1, "hours_each": 2 })).await;
    ada.call("POST", &format!("{path}/approve"), NONE).await;
    ada.call("POST", &format!("{path}/create-items"), NONE).await;

    // A task whose work item is in the bin can have a new one.
    let task = ada.get(&path).await["lines"][0]["item_id"].clone();
    ada.call("DELETE", &format!("/items/{task}"), NONE).await;
    assert_eq!(ada.get(&path).await["lines"][0]["item_id"], NONE);
    assert_eq!(ada.call("POST", &format!("{path}/create-items"), NONE).await["created"], 1);

    ada.call("DELETE", &path, NONE).await;
    ada.refused("GET", &path, NONE, StatusCode::NOT_FOUND, "estimate").await;
    ada.refused("GET", &format!("{path}/export"), NONE, StatusCode::NOT_FOUND, "estimate").await;
    assert_eq!(count(&ada.get(&estimates).await), 0);
    ada.call("POST", &format!("/bin/estimate/{id}/restore"), NONE).await;
    assert_eq!(ada.get(&path).await["hours"], 2.0);
}

#[tokio::test]
async fn the_bin_empties_itself_after_thirty_days() {
    let server = Server::new();
    let ada = server.set_up().await;
    let project = ada.project("WEB").await;
    for title in ["Old", "Recent"] {
        let item = ada.item(&project, json!({ "title": title })).await;
        let upload = format!("/items/{}/attachments?name=a.txt", item["id"]);
        assert_eq!(server.request("POST", &upload, &ada.cookie, b"hello".to_vec()).await.0, StatusCode::OK);
        ada.call("DELETE", &format!("/items/{}", item["id"]), NONE).await;
    }
    let age = |title: &str, days: i64| {
        let time = (Utc::now() - Duration::days(days)).format("%Y-%m-%dT%H:%M:%SZ").to_string();
        server.app.db().execute("UPDATE items SET deleted_at = ? WHERE title = ?", [&time, title]).unwrap();
    };
    age("Old", 31);
    age("Recent", 29);
    bin::empty(&server.app).unwrap();
    assert_eq!(titles(&ada, &project).await, ["Recent"]);
    assert_eq!(std::fs::read_dir(server.folder.0.join("files")).unwrap().count(), 1);
}

#[tokio::test]
async fn nightly_backups_keep_the_last_few() {
    let server = Server::new();
    let ada = server.set_up().await;
    let project = ada.project("WEB").await;
    let item = ada.item(&project, json!({ "title": "Keep me" })).await;
    let upload = format!("/items/{}/attachments?name=a.txt", item["id"]);
    assert_eq!(server.request("POST", &upload, &ada.cookie, b"hello".to_vec()).await.0, StatusCode::OK);
    ada.call("DELETE", &format!("/items/{}", item["id"]), NONE).await;
    ada.add_person("Mel", &project, "admin").await;
    let mel = server.sign_in("mel@example.com").await;
    let address = "/admin/backups";
    for method in ["GET", "POST"] {
        mel.refused(method, address, NONE, StatusCode::FORBIDDEN, "administrator").await;
    }
    let settings = |time: Value, kept: i64| json!({ "time": time, "kept": kept });
    mel.refused("PATCH", address, settings(NONE, 3), StatusCode::FORBIDDEN, "administrator").await;
    for wrong in [settings(json!("25:00"), 3), settings(NONE, 0)] {
        ada.refused("PATCH", address, wrong, StatusCode::UNPROCESSABLE_ENTITY, "").await;
    }

    // On from the start, but nothing is made until the first night.
    let start = ada.get(address).await;
    assert_eq!((&start["time"], &start["kept"], &start["backups"]), (&json!("02:00"), &json!(7), &json!([])));
    let now = Utc::now();
    assert!(!nightly::back_up_if_due(&server.app, now));
    ada.call("PATCH", address, settings(json!("03:30"), 2)).await;

    // Files that people put in the folder themselves are left alone.
    let folder = server.folder.0.join("backups");
    std::fs::create_dir_all(&folder).unwrap();
    for name in ["project-hub-mine.tar", "notes.txt"] {
        std::fs::write(folder.join(name), "mine").unwrap();
    }
    for night in 1..=4 {
        assert!(nightly::back_up_if_due(&server.app, now + Duration::days(night)));
        assert!(!nightly::back_up_if_due(&server.app, now + Duration::days(night) + Duration::minutes(1)));
    }
    let list = ada.get(address).await;
    assert_eq!((count(&list["backups"]), &list["problem"]), (2, &NONE));
    assert!(list["backups"][0]["created_at"].as_str() > list["backups"][1]["created_at"].as_str());
    let names: BTreeSet<_> = std::fs::read_dir(&folder).unwrap().map(|file| file.unwrap().file_name()).collect();
    assert_eq!(names.len(), 4, "{names:?}");

    // One of them brings everything back, with the bin.
    let name = list["backups"][0]["name"].as_str().unwrap();
    let (status, _, archive) = server.request("GET", &format!("{address}/{name}"), &ada.cookie, vec![]).await;
    assert_eq!(status, StatusCode::OK);
    assert_ne!(server.request("GET", &format!("{address}/{name}"), &mel.cookie, vec![]).await.0, StatusCode::OK);
    for other in ["notes.txt", "..%2Fdata.db"] {
        ada.refused("GET", &format!("{address}/{other}"), NONE, StatusCode::NOT_FOUND, "backup").await;
    }
    let file = server.folder.0.join("saved.tar");
    std::fs::write(&file, archive).unwrap();
    let elsewhere = Folder::new();
    backup::restore(&file, &elsewhere.0).unwrap();
    let restored = Server::open(elsewhere);
    let ada_again = restored.sign_in("ada@example.com").await;
    ada_again.call("POST", &format!("/bin/item/{}/restore", item["id"]), NONE).await;
    assert_eq!(ada_again.get("/items/by-key/WEB-1").await["attachments"][0]["name"], "a.txt");
}

#[tokio::test]
async fn a_failed_backup_is_reported_and_tried_again() {
    let server = Server::new();
    let ada = server.set_up().await;
    // A file where the folder should go.
    let folder = server.folder.0.join("backups");
    std::fs::write(&folder, "in the way").unwrap();
    ada.refused("POST", "/admin/backups", NONE, StatusCode::CONFLICT, "couldn't be made").await;
    assert!(ada.get("/home").await["backup_problem"].is_string());
    let project = ada.project("WEB").await;
    ada.add_person("Mel", &project, "member").await;
    assert_eq!(server.sign_in("mel@example.com").await.get("/home").await["backup_problem"], NONE);

    std::fs::remove_file(&folder).unwrap();
    assert!(nightly::back_up_if_due(&server.app, Utc::now() + Duration::minutes(61)));
    assert_eq!(ada.get("/home").await["backup_problem"], NONE);
    // Turned off, none are made however long it has been.
    ada.call("PATCH", "/admin/backups", json!({ "time": null, "kept": 2 })).await;
    assert!(!nightly::back_up_if_due(&server.app, Utc::now() + Duration::days(9)));
}
