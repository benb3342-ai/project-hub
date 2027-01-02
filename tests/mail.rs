//! Sending the inbox by email, through a small stand-in for a mail server.

mod common;

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};

use axum::http::StatusCode;
use common::Server;
use project_hub::mail::send_news;
use serde_json::{Value, json};

#[derive(Default)]
struct Post {
    emails: Mutex<Vec<String>>,
    /// Refuses emails to addresses with this in them.
    unknown: Mutex<Option<&'static str>>,
}

/// Starts the stand-in, and gives back its port.
fn start(post: &Arc<Post>) -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let post = post.clone();
    std::thread::spawn(move || {
        for socket in listener.incoming() {
            let mut socket = socket.unwrap();
            let mut lines = BufReader::new(socket.try_clone().unwrap()).lines().map_while(Result::ok);

            socket.write_all(b"220 stand-in\r\n").unwrap();
            while let Some(line) = lines.next() {
                let unknown = *post.unknown.lock().unwrap();
                let reply = match line.split([' ', ':']).next().unwrap() {
                    "EHLO" => "250-stand-in\r\n250 AUTH PLAIN",
                    "AUTH" if line.ends_with("AGh1YgBzZWNyZXQ=") => "235 welcome",
                    "AUTH" => "535 no",
                    "RCPT" if unknown.is_some_and(|name| line.contains(name)) => "550 nobody here by that name",
                    "DATA" => {
                        socket.write_all(b"354 go on\r\n").unwrap();
                        let email = lines.by_ref().take_while(|line| line != ".").collect::<Vec<_>>().join("\n");
                        post.emails.lock().unwrap().push(email);
                        "250 thank you"
                    }
                    "QUIT" => break,
                    _ => "250 fine",
                };
                socket.write_all(format!("{reply}\r\n").as_bytes()).unwrap();
            }
        }
    });
    port
}

fn settings(port: u16) -> Value {
    json!({ "is_on": true, "host": "127.0.0.1", "port": port, "security": "none", "username": "hub",
            "password": "secret", "keep_password": false, "sender": "hub@example.com", "site": "https://hub.example.com/" })
}

#[tokio::test(flavor = "multi_thread")]
async fn news_is_sent_once_to_people_who_want_it() {
    let post = Arc::new(Post::default());
    let port = start(&post);
    let server = Server::new();
    let ada = server.set_up().await;
    let project = ada.project("WEB").await;
    let grace_id = ada.add_person("Grace", &project, "member").await;
    let grace = server.sign_in("grace@example.com").await;
    let take = || std::mem::take(&mut *post.emails.lock().unwrap());
    let send = |minutes| {
        let app = server.app.clone();
        tokio::task::spawn_blocking(move || send_news(&app, minutes).map_err(|problem| problem.message).unwrap())
    };

    // What happened before emails were turned on is never sent.
    ada.item(&project, json!({ "title": "Old news", "assignee_id": grace_id })).await;
    grace.refused("PUT", "/admin/mail", settings(port), StatusCode::FORBIDDEN, "").await;
    ada.refused("POST", "/admin/mail/test", json!(null), StatusCode::UNPROCESSABLE_ENTITY, "Turn on").await;
    let mut wrong = settings(port);
    wrong["password"] = json!("wrong");
    ada.call("PUT", "/admin/mail", wrong).await;
    ada.refused("POST", "/admin/mail/test", json!(null), StatusCode::UNPROCESSABLE_ENTITY, "didn't accept").await;
    ada.call("PUT", "/admin/mail", settings(port)).await;
    ada.call("POST", "/admin/mail/test", json!(null)).await;
    let emails = take();
    assert!(emails.len() == 1 && emails[0].contains("ada@example.com"), "{emails:?}");
    let shown = ada.get("/admin/mail").await;
    assert_eq!((&shown["password"], &shown["is_password_set"]), (&json!(""), &json!(true)));
    let mut elsewhere = settings(port);
    elsewhere["host"] = json!("elsewhere.example.com");
    elsewhere["keep_password"] = json!(true);
    ada.refused("PUT", "/admin/mail", elsewhere, StatusCode::UNPROCESSABLE_ENTITY, "password again").await;

    // News waits a few minutes, then comes once.
    ada.item(&project, json!({ "title": "Fit the rack", "assignee_id": grace_id })).await;
    send(5).await.unwrap();
    assert!(take().is_empty());
    send(0).await.unwrap();
    send(0).await.unwrap();
    let emails = take();
    assert_eq!(emails.len(), 1, "{emails:?}");
    for words in [
        "Subject: WEB-2 Fit the rack",
        "To: Grace <grace@example.com>",
        "Ada assigned this to you.",
        "https://hub.example.com/p/WEB/board?item=WEB-2",
        "https://hub.example.com/account",
    ] {
        assert!(emails[0].contains(words), "no {words:?} in {}", emails[0]);
    }

    // By default, other people's changes stay in the inbox. Those who want everything get it all in one email.
    let item = grace.get("/items/by-key/WEB-2").await;
    let path = format!("/items/{}", item["id"]);
    ada.call("PATCH", &path, json!({ "priority": "high" })).await;
    send(0).await.unwrap();
    assert!(take().is_empty());
    grace.call("PUT", "/me/email", json!({ "email_news": "all" })).await;
    ada.call("PATCH", &path, json!({ "priority": "low" })).await;
    ada.call("POST", &format!("{path}/comments"), json!({ "body": "Mind the\ncables" })).await;
    ada.item(&project, json!({ "title": "Café wiring", "assignee_id": grace_id })).await;
    send(0).await.unwrap();
    let emails = take();
    assert_eq!(emails.len(), 1, "{emails:?}");
    assert!(emails[0].contains("Subject: 3 updates in Project Hub"), "{}", emails[0]);
    for words in ["changed the priority from high to low.", "Ada commented:\n> Mind the\n> cables"] {
        assert!(emails[0].replace("=\n", "").contains(words), "no {words:?} in {}", emails[0]);
    }

    // Nothing is sent about what has been read, to people who want nothing, or from a project they have left.
    let new = json!({ "title": "Read already", "assignee_id": grace_id });
    ada.item(&project, new.clone()).await;
    grace.call("POST", "/notifications/read", json!({})).await;
    send(0).await.unwrap();
    grace.call("PUT", "/me/email", json!({ "email_news": "none" })).await;
    ada.item(&project, new.clone()).await;
    send(0).await.unwrap();
    grace.call("PUT", "/me/email", json!({ "email_news": "mine" })).await;
    ada.item(&project, new.clone()).await;
    ada.call("DELETE", &format!("/projects/{}/members/{grace_id}", project["id"]), json!(null)).await;
    send(0).await.unwrap();
    assert!(take().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn news_waits_for_a_mail_server_that_is_down() {
    let post = Arc::new(Post::default());
    let port = start(&post);
    let server = Server::new();
    let ada = server.set_up().await;
    let project = ada.project("WEB").await;
    let grace_id = ada.add_person("Grace", &project, "member").await;
    let alan_id = ada.add_person("Alan", &project, "member").await;
    let send = || {
        let app = server.app.clone();
        tokio::task::spawn_blocking(move || send_news(&app, 0).map_err(|problem| problem.message).unwrap())
    };
    let problem = async || ada.get("/home").await["mail_problem"].clone();

    // Nothing listens on this port.
    let mut down = settings(1);
    down["keep_password"] = json!(false);
    ada.call("PUT", "/admin/mail", down).await;
    ada.item(&project, json!({ "title": "For Grace", "assignee_id": grace_id })).await;
    send().await.unwrap();
    assert!(problem().await.as_str().unwrap().contains("couldn't reach 127.0.0.1"));
    ada.call("PUT", "/admin/mail", settings(port)).await;
    assert_eq!(problem().await, json!(null));

    // One address that the mail server refuses doesn't hold up everyone else, and isn't tried again.
    *post.unknown.lock().unwrap() = Some("grace");
    ada.item(&project, json!({ "title": "For Alan", "assignee_id": alan_id })).await;
    send().await.unwrap();
    assert!(problem().await.as_str().unwrap().contains("nobody here"));
    *post.unknown.lock().unwrap() = None;
    ada.item(&project, json!({ "title": "Again", "assignee_id": grace_id })).await;
    send().await.unwrap();
    assert_eq!(problem().await, json!(null));
    let emails = post.emails.lock().unwrap();
    assert_eq!(emails.len(), 2, "{emails:?}");
    assert!(emails[0].contains("For Alan") && emails[1].contains("Again") && !emails[1].contains("For Grace"));
}
