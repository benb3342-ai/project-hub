//! Signing in with a company account, against a small stand-in for a company's directory.

mod common;

use std::sync::{Arc, Mutex};

use axum::http::StatusCode;
use common::{PASSWORD, Server};
use futures_util::{SinkExt, StreamExt};
use ldap3_proto::proto::{LdapFilter, LdapPartialAttribute, LdapResultCode, LdapSearchResultEntry};
use ldap3_proto::{LdapCodec, ServerOps};
use project_hub::directory::check_everyone;
use serde_json::{Value, json};
use tokio::net::{TcpListener, TcpStream};
use tokio_util::codec::Framed;

const READER: &str = "cn=reader,dc=example,dc=com";

#[derive(Clone)]
struct Entry {
    password: &'static str,
    attributes: Vec<(&'static str, String)>,
}

impl Entry {
    fn new(username: &str, id: (&'static str, &str), name: &str, password: &'static str) -> Entry {
        let attributes = vec![
            ("objectClass", "person".to_owned()),
            (id.0, id.1.to_owned()),
            ("uid", username.to_owned()),
            ("cn", name.to_owned()),
            ("mail", format!("{username}@example.com")),
            ("memberOf", "cn=hub,dc=example,dc=com".to_owned()),
        ];
        Entry { password, attributes }
    }

    fn dn(&self) -> String {
        format!("uid={},dc=example,dc=com", self.get("uid"))
    }

    fn get(&self, name: &str) -> &str {
        self.attributes.iter().find(|(other, _)| *other == name).map_or("", |(_, value)| value)
    }

    fn set(&mut self, name: &'static str, value: &str) {
        self.attributes.retain(|(other, _)| *other != name);
        self.attributes.push((name, value.to_owned()));
    }

    fn matches(&self, filter: &LdapFilter) -> bool {
        match filter {
            LdapFilter::And(all) => all.iter().all(|one| self.matches(one)),
            LdapFilter::Or(any) => any.iter().any(|one| self.matches(one)),
            LdapFilter::Equality(name, value) => {
                self.attributes.iter().any(|(other, found)| other.eq_ignore_ascii_case(name) && found == value)
            }
            LdapFilter::Present(name) => self.attributes.iter().any(|(other, _)| other.eq_ignore_ascii_case(name)),
            other => panic!("unexpected search: {other:?}"),
        }
    }
}

type People = Arc<Mutex<Vec<Entry>>>;

async fn answer(socket: TcpStream, people: People) {
    let mut messages = Framed::new(socket, LdapCodec::default());
    let mut is_reader = false;
    while let Some(Ok(message)) = messages.next().await {
        let replies = match ServerOps::try_from(message) {
            Ok(ServerOps::SimpleBind(bind)) => {
                is_reader = bind.dn == READER && bind.pw == "reader password";
                let people = people.lock().unwrap();
                // Like a real directory, an empty password is always welcome, and proves nothing.
                let is_person = people.iter().any(|person| person.dn() == bind.dn && person.password == bind.pw);
                let is_right = is_reader || is_person || bind.pw.is_empty();
                vec![if is_right { bind.gen_success() } else { bind.gen_invalid_cred() }]
            }
            Ok(ServerOps::Search(search)) if !is_reader => {
                vec![search.gen_error(LdapResultCode::InsufficentAccessRights, String::new())]
            }
            Ok(ServerOps::Search(search)) => {
                let people = people.lock().unwrap();
                let found = people.iter().filter(|person| person.matches(&search.filter)).map(|person| {
                    let attributes = person.attributes.iter().map(|(name, value)| LdapPartialAttribute {
                        atype: (*name).to_owned(),
                        vals: vec![value.clone().into_bytes()],
                    });
                    search.gen_result_entry(LdapSearchResultEntry { dn: person.dn(), attributes: attributes.collect() })
                });
                found.chain([search.gen_success()]).collect()
            }
            _ => return,
        };
        for reply in replies {
            messages.send(reply).await.unwrap();
        }
    }
}

/// Starts the stand-in. Stopping the task it gives back is like the directory going down.
async fn start(people: &People) -> (String, tokio::task::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("ldap://{}", listener.local_addr().unwrap());
    let people = people.clone();
    let running = tokio::spawn(async move {
        while let Ok((socket, _)) = listener.accept().await {
            tokio::spawn(answer(socket, people.clone()));
        }
    });
    (address, running)
}

fn settings(address: &str) -> Value {
    json!({ "is_on": true, "address": address, "is_insecure": true, "reader": READER, "base": "dc=example,dc=com",
            "reader_password": "reader password", "keep_password": false, "adds_people": false })
}

async fn sign_in(server: &Server, email: &str, password: &str) -> (StatusCode, String) {
    let body = json!({ "email": email, "password": password }).to_string().into_bytes();
    let (status, _, body) = server.request("POST", "/login", "", body).await;
    (status, String::from_utf8(body).unwrap())
}

#[tokio::test(flavor = "multi_thread")]
async fn people_sign_in_with_their_company_account() {
    let people: People = Arc::new(Mutex::new(vec![
        Entry::new("grace", ("entryUUID", "id-1"), "Grace Hopper", "grace at work"),
        Entry::new("alan", ("objectGUID", "0123456789ABCDEF"), "Alan Turing", "alan at work"),
        Entry::new("joan", ("entryUUID", "id-3"), "Joan Clarke", "joan at work"),
    ]));
    let (address, running) = start(&people).await;
    let server = Server::new();
    let ada = server.set_up().await;
    let project = ada.project("WEB").await;

    // The settings must work before they can be turned on, and the password is kept secret.
    let mut wrong = settings(&address);
    wrong["reader_password"] = json!("nope");
    ada.refused("PUT", "/admin/directory", wrong, StatusCode::UNPROCESSABLE_ENTITY, "didn't accept").await;
    let mut empty = settings(&address);
    empty["group"] = json!("cn=nobody,dc=example,dc=com");
    ada.refused("PUT", "/admin/directory", empty, StatusCode::UNPROCESSABLE_ENTITY, "nobody").await;
    assert_eq!(server.sign_in("ada@example.com").await.get("/status").await["is_directory_on"], false);
    let mut new = settings(&address);
    new["group"] = json!("cn=hub,dc=example,dc=com");
    assert_eq!(ada.call("PUT", "/admin/directory", new.clone()).await["found"], 3);
    let shown = ada.get("/admin/directory").await;
    assert_eq!((&shown["reader_password"], &shown["is_password_set"]), (&json!(""), &json!(true)));
    new["keep_password"] = json!(true);
    new["reader_password"] = json!("");
    ada.call("PUT", "/admin/directory", new.clone()).await;
    let mut elsewhere = new.clone();
    elsewhere["address"] = json!("ldap://elsewhere.example.com");
    ada.refused("PUT", "/admin/directory", elsewhere, StatusCode::UNPROCESSABLE_ENTITY, "password again").await;

    // Only people with an account can come in, unless the directory may add them.
    assert_eq!(sign_in(&server, "grace", "grace at work").await.0, StatusCode::FORBIDDEN);
    let grace = json!({ "name": "Grace", "email": "grace@example.com", "is_from_directory": true });
    let grace_id = ada.call("POST", "/users", grace).await["id"].as_i64().unwrap();
    for (name, password) in
        [("grace", "wrong"), ("grace", ""), ("grace)(uid=*", "grace at work"), ("*", "grace at work")]
    {
        assert_eq!(sign_in(&server, name, password).await.0, StatusCode::UNAUTHORIZED, "{name} {password}");
    }
    let given = json!({ "email": "grace", "password": "grace at work" });
    let grace = server.sign_in_through("/login", given).await;
    let me = grace.get("/me").await;
    assert_eq!((&me["id"], &me["is_password_here"]), (&json!(grace_id), &json!(false)));
    // Anything that asks for a password takes the company's one.
    let token = json!({ "name": "Mine", "can_write": false, "password": "wrong" });
    grace.refused("POST", "/me/tokens", token, StatusCode::UNPROCESSABLE_ENTITY, "password").await;
    grace.call("POST", "/me/tokens", json!({ "name": "Mine", "can_write": false, "password": "grace at work" })).await;
    let change = json!({ "current": "grace at work", "new": "something new" });
    grace.refused("POST", "/me/password", change, StatusCode::CONFLICT, "company account").await;
    new["adds_people"] = json!(true);
    ada.call("PUT", "/admin/directory", new.clone()).await;
    let given = json!({ "email": "alan@example.com", "password": "alan at work" });
    let alan = server.sign_in_through("/login", given).await;
    assert_eq!(alan.get("/me").await["name"], "Alan Turing");
    assert_eq!(alan.get("/projects").await, json!([]));

    // An account with its own password isn't handed over because an email address matches.
    let joan_id = ada.add_person("Joan", &project, "member").await;
    assert_eq!(sign_in(&server, "joan@example.com", "joan at work").await.0, StatusCode::UNAUTHORIZED);
    let (status, words) = sign_in(&server, "joan", "joan at work").await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{words}");
    server.sign_in("joan@example.com").await;
    ada.call("PATCH", &format!("/users/{joan_id}"), json!({ "is_from_directory": true })).await;
    assert_eq!(sign_in(&server, "joan@example.com", PASSWORD).await.0, StatusCode::UNAUTHORIZED);
    assert_eq!(sign_in(&server, "joan", "joan at work").await.0, StatusCode::OK);

    // Someone else who is later given Joan's address at work doesn't get Joan's account.
    people.lock().unwrap()[2] = Entry::new("joan", ("entryUUID", "id-9"), "Joan Jett", "another joan");
    assert_eq!(sign_in(&server, "joan", "another joan").await.0, StatusCode::UNAUTHORIZED);

    // People who leave are locked out, and someone whose account is turned off. Coming back lets them in again.
    people.lock().unwrap()[1].set("userAccountControl", "514");
    check_everyone(&server.app).await.unwrap();
    assert_eq!(alan.try_call("GET", "/me", json!(null)).await.0, StatusCode::UNAUTHORIZED);
    assert_eq!(sign_in(&server, "alan", "alan at work").await.0, StatusCode::UNAUTHORIZED);
    grace.get("/me").await;
    let gone = ada.get("/users").await;
    let is_gone = |name: &str| gone.as_array().unwrap().iter().any(|one| one["name"] == name && one["is_gone"] == true);
    assert!(is_gone("Alan Turing") && is_gone("Joan") && !is_gone("Grace"));
    people.lock().unwrap()[1].set("userAccountControl", "512");
    check_everyone(&server.app).await.unwrap();
    alan.get("/me").await;

    // With the directory down nobody is thrown out, and administrators can still get in.
    running.abort();
    let _ = running.await;
    check_everyone(&server.app).await.unwrap_err();
    grace.get("/me").await;
    assert_eq!(sign_in(&server, "grace", "grace at work").await.0, StatusCode::SERVICE_UNAVAILABLE);
    server.sign_in("ada@example.com").await;
    new["is_on"] = json!(false);
    ada.call("PUT", "/admin/directory", new).await;
    assert_eq!(sign_in(&server, "grace", "grace at work").await.0, StatusCode::UNAUTHORIZED);
    let back = json!({ "is_from_directory": false });
    let path = format!("/users/{grace_id}");
    ada.refused("PATCH", &path, back, StatusCode::UNPROCESSABLE_ENTITY, "password").await;
    ada.call("PATCH", &path, json!({ "is_from_directory": false, "password": PASSWORD })).await;
    server.sign_in("grace@example.com").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_mistake_never_locks_out_every_administrator() {
    let people: People = Arc::new(Mutex::new(vec![
        Entry::new("ada", ("entryUUID", "id-1"), "Ada Lovelace", "ada at work"),
        Entry::new("grace", ("entryUUID", "id-2"), "Grace Hopper", "grace at work"),
    ]));
    let (address, _running) = start(&people).await;
    let server = Server::new();
    let ada = server.set_up().await;
    ada.call("PUT", "/admin/directory", settings(&address)).await;
    let id = ada.get("/me").await["id"].clone();
    ada.call("PATCH", &format!("/users/{id}"), json!({ "is_from_directory": true })).await;
    // An administrator has both passwords.
    assert_eq!(sign_in(&server, "ada", "ada at work").await.0, StatusCode::OK);
    server.sign_in("ada@example.com").await;

    people.lock().unwrap().remove(0);
    check_everyone(&server.app).await.unwrap();
    assert_eq!(ada.get("/me").await["is_gone"], false);
    // With somebody else to run things, an administrator who leaves is locked out like anyone else.
    let second = json!({ "name": "Eve", "email": "eve@example.com", "password": PASSWORD, "is_admin": true });
    ada.call("POST", "/users", second).await;
    check_everyone(&server.app).await.unwrap();
    assert_eq!(ada.try_call("GET", "/me", json!(null)).await.0, StatusCode::UNAUTHORIZED);
    assert_eq!(sign_in(&server, "ada@example.com", PASSWORD).await.0, StatusCode::UNAUTHORIZED);
}
