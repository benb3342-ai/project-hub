//! Tests for comments on wiki pages, page templates, and putting pages in order.

mod common;

use axum::http::StatusCode;
use common::{BACK_TO_16, Folder, Person, Server};
use rusqlite::Connection;
use serde_json::{Value, json};

const WRONG: StatusCode = StatusCode::UNPROCESSABLE_ENTITY;

async fn page(ada: &Person<'_>, project: &Value, title: &str, parent: &Value) -> Value {
    let new = json!({ "title": title, "parent_id": parent });
    ada.call("POST", &format!("/projects/{}/pages", project["id"]), new).await["id"].clone()
}

/// The pages in the order they show, each with its parent's title.
async fn tree(ada: &Person<'_>, project: &Value) -> Vec<String> {
    let pages = ada.get(&format!("/projects/{}/pages", project["id"])).await;
    let pages = pages.as_array().unwrap();
    let title = |id: &Value| pages.iter().find(|page| page["id"] == *id).map(|page| page["title"].as_str().unwrap());
    let mut shown = Vec::new();
    for parent in std::iter::once(&json!(null)).chain(pages.iter().map(|page| &page["id"])) {
        for page in pages.iter().filter(|page| page["parent_id"] == *parent) {
            let name = page["title"].as_str().unwrap();
            shown.push(title(parent).map_or(name.to_owned(), |parent| format!("{parent}/{name}")));
        }
    }
    shown
}

#[tokio::test]
async fn pages_can_go_in_any_order() {
    let server = Server::new();
    let ada = server.set_up().await;
    let project = ada.project("WEB").await;
    let none = json!(null);
    let zebra = page(&ada, &project, "Zebra", &none).await;
    let apple = page(&ada, &project, "Apple", &none).await;
    let mango = page(&ada, &project, "Mango", &none).await;
    // New pages go last.
    assert_eq!(tree(&ada, &project).await, ["Zebra", "Apple", "Mango"]);
    let go = async |id: &Value, parent: &Value, before: &Value| {
        ada.call("POST", &format!("/pages/{id}/move"), json!({ "parent_id": parent, "before_id": before })).await;
        tree(&ada, &project).await
    };
    assert_eq!(go(&mango, &none, &zebra).await, ["Mango", "Zebra", "Apple"]);
    assert_eq!(go(&zebra, &none, &none).await, ["Mango", "Apple", "Zebra"]);
    assert_eq!(go(&zebra, &apple, &none).await, ["Mango", "Apple", "Apple/Zebra"]);
    assert_eq!(go(&mango, &apple, &zebra).await, ["Apple", "Apple/Mango", "Apple/Zebra"]);
    let inside = json!({ "parent_id": zebra, "before_id": null });
    ada.refused("POST", &format!("/pages/{apple}/move"), inside, WRONG, "underneath itself").await;
    // Moving isn't a new version, and editing leaves a page where it was.
    let found = ada.get(&format!("/pages/{mango}")).await;
    assert_eq!(found["version"], 1);
    let edit = json!({ "title": "Mango", "body": "Ripe", "parent_id": apple, "version": 1 });
    ada.call("PATCH", &format!("/pages/{mango}"), edit).await;
    assert_eq!(tree(&ada, &project).await, ["Apple", "Apple/Mango", "Apple/Zebra"]);

    ada.add_person("Vic", &project, "viewer").await;
    let vic = server.sign_in("vic@example.com").await;
    let top = json!({ "parent_id": null, "before_id": null });
    vic.refused("POST", &format!("/pages/{mango}/move"), top, StatusCode::FORBIDDEN, "member").await;
}

#[tokio::test]
async fn an_upgrade_keeps_pages_in_their_old_order() {
    let server = Server::new();
    let ada = server.set_up().await;
    let project = ada.project("WEB").await;
    for title in ["pear", "Apple", "Fig"] {
        page(&ada, &project, title, &json!(null)).await;
    }
    let elsewhere = Folder::new();
    std::fs::create_dir_all(&elsewhere.0).unwrap();
    server.app.db().execute("VACUUM INTO ?", [elsewhere.0.join("data.db").to_str().unwrap()]).unwrap();
    let old = Connection::open(elsewhere.0.join("data.db")).unwrap();
    old.execute_batch(BACK_TO_16).unwrap();
    old.pragma_update(None, "user_version", 16).unwrap();
    drop(old);
    let server = Server::open(elsewhere);
    let ada = server.sign_in("ada@example.com").await;
    assert_eq!(tree(&ada, &project).await, ["Apple", "Fig", "pear"]);
}

#[tokio::test]
async fn pages_can_be_discussed() {
    let server = Server::new();
    let ada = server.set_up().await;
    let project = ada.project("WEB").await;
    for (name, role) in [("Mo", "member"), ("Jo", "member"), ("Vic", "viewer")] {
        ada.add_person(name, &project, role).await;
    }
    let [mo, jo, vic] = [
        server.sign_in("mo@example.com").await,
        server.sign_in("jo@example.com").await,
        server.sign_in("vic@example.com").await,
    ];
    let id = page(&ada, &project, "Guide", &json!(null)).await;
    let path = format!("/pages/{id}");
    let comments = format!("{path}/comments");

    let about = json!({ "body": "Is this right, @Jo?", "quote": "ten volts", "place": 1 });
    let first = mo.call("POST", &comments, about).await["id"].clone();
    let reply = ada.call("POST", &comments, json!({ "body": "Twelve", "parent_id": first })).await["id"].clone();
    let found = vic.get(&path).await["comments"].clone();
    assert_eq!((&found[0]["quote"], &found[0]["place"]), (&json!("ten volts"), &json!(1)));
    assert_eq!((&found[1]["parent_id"], &found[1]["user_name"]), (&first, &json!("Ada")));

    // Ada follows what she wrote, Jo was mentioned, and Mo hears about the reply.
    let inbox = async |person: &Person<'_>| -> Vec<(String, String)> {
        let found = person.get("/notifications?unread=true").await;
        let words = |entry: &Value, name: &str| entry[name].as_str().unwrap_or_default().to_owned();
        found.as_array().unwrap().iter().map(|entry| (words(entry, "kind"), words(entry, "comment"))).collect()
    };
    let news = |kind: &str, comment: &str| (kind.to_owned(), comment.to_owned());
    assert_eq!(inbox(&ada).await, [news("commented", "Is this right, @Jo?")]);
    assert_eq!(inbox(&jo).await, [news("commented", "Twelve"), news("mentioned", "Is this right, @Jo?")]);
    assert_eq!(inbox(&mo).await, [news("commented", "Twelve")]);

    // Anyone in the project can find them by searching.
    let search = vic.get("/search?q=twelve").await;
    assert_eq!((&search["page_comments"][0]["page_id"], &search["page_comments"][0]["title"]), (&id, &json!("Guide")));

    let first_path = format!("/page-comments/{first}");
    jo.call("PATCH", &first_path, json!({ "is_resolved": true })).await;
    assert_eq!(ada.get(&path).await["comments"][0]["is_resolved"], true);
    // A reply opens it again.
    jo.call("POST", &comments, json!({ "body": "Wait", "parent_id": first })).await;
    assert_eq!(ada.get(&path).await["comments"][0]["is_resolved"], false);
    jo.refused("PATCH", &first_path, json!({ "body": "Mine" }), StatusCode::FORBIDDEN, "your own").await;
    jo.refused("DELETE", &first_path, json!(null), StatusCode::FORBIDDEN, "wrote").await;
    vic.refused("POST", &comments, json!({ "body": "Hi" }), StatusCode::FORBIDDEN, "member").await;
    let nested = json!({ "body": "Deep", "parent_id": reply });
    ada.refused("POST", &comments, nested, StatusCode::NOT_FOUND, "replied to").await;
    ada.refused("POST", &comments, json!({ "body": " " }), WRONG, "empty").await;
    mo.call("PATCH", &first_path, json!({ "body": "Is it?" })).await;

    // Deleting one hides its replies and its news, until its author brings it back from the bin.
    mo.call("DELETE", &first_path, json!(null)).await;
    assert_eq!(ada.get(&path).await["comments"], json!([]));
    assert_eq!(inbox(&jo).await, []);
    let bin = format!("/projects/{}/bin", project["id"]);
    let found = mo.get(&bin).await;
    assert_eq!((&found[0]["kind"], &found[0]["key"]), (&json!("page_comment"), &json!("Guide")));
    assert_eq!(jo.get(&bin).await, json!([]));
    mo.call("POST", &format!("/bin/page_comment/{first}/restore"), json!(null)).await;
    assert_eq!(ada.get(&path).await["comments"].as_array().unwrap().len(), 3);
    ada.call("DELETE", &first_path, json!(null)).await;
    ada.call("DELETE", &format!("/bin/page_comment/{first}"), json!(null)).await;
    assert_eq!(ada.get(&bin).await, json!([]));
}

#[tokio::test]
async fn projects_keep_page_templates() {
    let server = Server::new();
    let ada = server.set_up().await;
    let project = ada.project("WEB").await;
    ada.add_person("Vic", &project, "viewer").await;
    let vic = server.sign_in("vic@example.com").await;
    let path = format!("/projects/{}/page-templates", project["id"]);
    let new = json!({ "name": "Site survey", "body": "# Access" });
    let id = ada.call("POST", &path, new.clone()).await["id"].clone();
    vic.refused("POST", &path, new, StatusCode::FORBIDDEN, "member").await;
    ada.refused("POST", &path, json!({ "name": "", "body": "" }), WRONG, "empty").await;
    ada.call("PATCH", &format!("/page-templates/{id}"), json!({ "name": "Survey", "body": "# Power" })).await;
    assert_eq!(vic.get(&path).await, json!([{ "id": id, "name": "Survey", "body": "# Power" }]));
    vic.refused("DELETE", &format!("/page-templates/{id}"), json!(null), StatusCode::FORBIDDEN, "member").await;
    ada.call("DELETE", &format!("/page-templates/{id}"), json!(null)).await;
    assert_eq!(vic.get(&path).await, json!([]));
}

#[tokio::test]
async fn drafts_are_private_and_go_once_saved() {
    let server = Server::new();
    let ada = server.set_up().await;
    let project = ada.project("WEB").await;
    ada.add_person("Grace", &project, "member").await;
    ada.add_person("Vera", &project, "viewer").await;
    let grace = server.sign_in("grace@example.com").await;
    let vera = server.sign_in("vera@example.com").await;
    let id = page(&ada, &project, "Guide", &json!(null)).await;
    let (address, draft_address) = (format!("/pages/{id}"), format!("/pages/{id}/draft"));
    let draft = |body: &str| json!({ "title": "Guide", "body": body, "parent_id": null, "version": 1 });

    assert!(ada.get(&address).await["draft"].is_null());
    ada.call("PUT", &draft_address, draft("Half a")).await;
    ada.call("PUT", &draft_address, draft("Half a sentence")).await;
    assert_eq!(ada.get(&address).await["draft"]["body"], "Half a sentence");
    assert!(grace.get(&address).await["draft"].is_null());
    vera.refused("PUT", &draft_address, draft("Mine"), StatusCode::FORBIDDEN, "member").await;

    // Someone else's save leaves it alone, and says so to whoever saves second.
    grace.call("PATCH", &address, draft("Grace was here")).await;
    let second = ada.get(&address).await;
    assert_eq!((&second["version"], &second["draft"]["version"]), (&json!(2), &json!(1)));
    ada.refused("PATCH", &address, draft("Half a sentence"), StatusCode::CONFLICT, "while you were editing").await;
    let mut mine = draft("Half a sentence");
    mine["version"] = json!(2);
    ada.call("PATCH", &address, mine).await;
    assert!(ada.get(&address).await["draft"].is_null());

    ada.call("PUT", &draft_address, draft("Never mind")).await;
    ada.call("DELETE", &draft_address, json!(null)).await;
    assert!(ada.get(&address).await["draft"].is_null());
}
