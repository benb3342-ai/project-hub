//! Linking work items to GitHub and Forgejo, using a stand-in Git server.

mod common;

use std::sync::{Arc, Mutex};

use axum::Router;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::IntoResponse;
use common::Server;
use serde_json::{Value, json};

/// What the stand-in Git server holds. Tests change it as they go.
#[derive(Default)]
struct Shelf {
    commits: Vec<Value>,
    branches: Vec<Value>,
    pulls: Vec<Value>,
    /// What was tested, by the rest of its address.
    builds: std::collections::HashMap<String, Value>,
    /// Whether the list of branches takes a second to arrive.
    is_slow: bool,
    /// Every branch someone asked to create, and where.
    created: Vec<(String, Value)>,
    /// Every request, so tests can check what was asked for.
    requests: Vec<String>,
}

type Shared = Arc<Mutex<Shelf>>;

const TOKEN: &str = "secret-token";

type Questions = Query<std::collections::HashMap<String, String>>;

async fn answer(shelf: State<Shared>, path: Path<String>, query: Questions, headers: HeaderMap) -> impl IntoResponse {
    let is_slow = shelf.lock().unwrap().is_slow && path.ends_with("/branches");
    let reply = find(shelf, path, query, headers);
    if is_slow {
        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
    }
    reply
}

fn find(
    State(shelf): State<Shared>,
    Path(path): Path<String>,
    Query(query): Questions,
    headers: HeaderMap,
) -> (StatusCode, HeaderMap, String) {
    let mut shelf = shelf.lock().unwrap();
    let token = headers.get("authorization").and_then(|value| value.to_str().ok()).unwrap_or_default().to_owned();
    shelf.requests.push(format!("{path} {token}"));
    let nothing = HeaderMap::new();
    if !token.ends_with(TOKEN) {
        return (StatusCode::NOT_FOUND, nothing, json!({}).to_string());
    }
    let (_, rest) = path.split_once("repos/Ada/Rack").unwrap_or(("", "missing"));
    let list = match rest {
        "" => {
            return (StatusCode::OK, nothing, json!({ "full_name": "Ada/Rack", "default_branch": "main" }).to_string());
        }
        "/branches" => shelf.branches.clone(),
        "/pulls" => shelf.pulls.clone(),
        "/commits" => shelf.commits.clone(),
        "/git/ref/heads/main" => {
            return (StatusCode::OK, nothing, json!({ "object": { "sha": "aaa" } }).to_string());
        }
        other if shelf.builds.contains_key(other) => {
            let found = shelf.builds[other].clone();
            let status = if found.is_null() { StatusCode::FORBIDDEN } else { StatusCode::OK };
            return (status, nothing, found.to_string());
        }
        _ => return (StatusCode::NOT_FOUND, nothing, json!({}).to_string()),
    };
    // Two to a page, to prove every page is read.
    let page: usize = query["page"].parse().unwrap();
    let mut headers = HeaderMap::new();
    if list.len() > page * 2 {
        headers.insert("link", "<http://ignored/>; rel=\"next\"".parse().unwrap());
    }
    let entries: Vec<Value> = list.into_iter().skip((page - 1) * 2).take(2).collect();
    (StatusCode::OK, headers, json!(entries).to_string())
}

/// Creates a branch, unless the name is taken or the token may only read.
async fn create(State(shelf): State<Shared>, Path(path): Path<String>, headers: HeaderMap, body: String) -> StatusCode {
    let new: Value = serde_json::from_str(&body).unwrap();
    if headers["authorization"].to_str().unwrap().contains("read-only") {
        return StatusCode::FORBIDDEN;
    }
    if body.contains("taken") {
        return StatusCode::UNPROCESSABLE_ENTITY;
    }
    shelf.lock().unwrap().created.push((path, new));
    StatusCode::CREATED
}

async fn git_server() -> (String, Shared) {
    let shelf = Shared::default();
    let router = Router::new().route("/{*path}", axum::routing::get(answer).post(create)).with_state(shelf.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, router).await });
    (address, shelf)
}

fn commit(sha: &str, message: &str) -> Value {
    let person = json!({ "name": "Ada", "date": "2030-01-01T10:00:00+01:00" });
    json!({ "sha": sha, "commit": { "message": message, "author": person, "committer": person } })
}

fn pull(number: i64, title: &str, branch: &str, merged_at: Option<&str>) -> Value {
    json!({
        "number": number, "title": title, "body": "See WEB-1", "head": { "label": format!("ada:{branch}"), "ref": format!("refs/pull/{number}/head") }, "user": { "login": "ada" },
        "state": if merged_at.is_some() { "closed" } else { "open" }, "draft": false,
        "merged_at": merged_at, "updated_at": merged_at.unwrap_or("2030-01-01T09:00:00Z"),
    })
}

/// A project WEB with three work items, and a Git server of the given kind. Returns the server's id.
async fn prepare(ada: &common::Person<'_>, kind: &str, address: &str) -> i64 {
    ada.call("POST", "/projects", json!({ "name": "Website", "key": "WEB" })).await;
    for title in ["Design", "Build", "Test"] {
        ada.call("POST", "/projects/1/items", json!({ "title": title })).await;
    }
    let server = json!({ "name": "Ours", "kind": kind, "address": format!("{address}/") });
    ada.call("POST", "/git-servers", server).await["id"].as_i64().unwrap()
}

async fn state_named(ada: &common::Person<'_>, name: &str) -> i64 {
    let project = ada.get("/projects/WEB").await;
    let states = project["states"].as_array().unwrap();
    states.iter().find(|state| state["name"] == name).unwrap()["id"].as_i64().unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn work_items_show_their_commits_branches_and_pull_requests() {
    for (kind, api, word, pull_page) in
        [("forgejo", "api/v1/repos/", "token", "pulls"), ("github", "api/v3/repos/", "Bearer", "pull")]
    {
        let (address, shelf) = git_server().await;
        {
            let mut shelf = shelf.lock().unwrap();
            shelf.commits = vec![
                commit("aaa", "WEB-1 first line\n\nMore about WEB-2"),
                commit("bbb", "Nothing to see"),
                commit("ccc", "WEB-99 doesn't exist"),
                commit("ddd", "WEB-1 again"),
            ];
            shelf.branches = vec![
                json!({ "name": "main", "commit": { "id": "aaa" } }),
                json!({ "name": "web-2-build #1", "commit": { "sha": "aaa" } }),
            ];
            shelf.pulls = vec![pull(7, "Build it", "web-2-build #1", None)];
        }
        let server = Server::new();
        let ada = server.set_up().await;
        let git = prepare(&ada, kind, &address).await;

        // Without the right token, nothing is linked.
        let link = json!({ "server_id": git, "name": "ada/rack" });
        let (status, body) = ada.try_call("POST", "/projects/1/repositories", link).await;
        assert_eq!(status, 422, "{body}");
        // The name can be pasted as an address, and takes the server's own spelling.
        let link = json!({ "server_id": git, "name": format!("{address}/Ada/Rack.git"), "token": TOKEN });
        let id = ada.call("POST", "/projects/1/repositories", link.clone()).await["id"].clone();
        assert_eq!(ada.try_call("POST", "/projects/1/repositories", link).await.0, 409);
        ada.call("POST", &format!("/repositories/{id}/check"), json!(null)).await;

        let repositories = ada.get("/projects/1/repositories").await;
        assert_eq!(repositories[0]["name"], "Ada/Rack");
        assert_eq!(repositories[0]["problem"], json!(null));
        assert_eq!(repositories[0]["is_token_set"], true);
        assert!(!repositories.to_string().contains(TOKEN));

        let first = ada.get("/items/by-key/WEB-1").await;
        let found: Vec<&str> = first["git"].as_array().unwrap().iter().map(|l| l["ref"].as_str().unwrap()).collect();
        // Every page was read, and the pull request's description counts too.
        assert_eq!(found, ["7", "aaa", "ddd"]);
        assert_eq!(first["git"][1]["title"], "WEB-1 first line");
        assert_eq!(first["git"][1]["happened_at"], "2030-01-01T09:00:00Z");

        let second = ada.get("/items/by-key/WEB-2").await;
        let mut urls: Vec<&str> =
            second["git"].as_array().unwrap().iter().map(|l| l["url"].as_str().unwrap()).collect();
        urls.sort();
        let branch_folder = if kind == "github" { "tree" } else { "src/branch" };
        assert_eq!(
            urls,
            [
                format!("{address}/Ada/Rack/commit/aaa"),
                format!("{address}/Ada/Rack/{pull_page}/7"),
                format!("{address}/Ada/Rack/{branch_folder}/web-2-build%20%231"),
            ]
        );
        let requests = shelf.lock().unwrap().requests.clone();
        assert!(
            requests.iter().any(|request| *request == format!("{api}Ada/Rack/commits {word} {TOKEN}")),
            "{requests:?}"
        );

        // A deleted branch goes away. Commits that were already read are not asked for again.
        shelf.lock().unwrap().branches.pop();
        shelf.lock().unwrap().requests.clear();
        ada.call("POST", &format!("/repositories/{id}/check"), json!(null)).await;
        let second = ada.get("/items/by-key/WEB-2").await;
        assert!(!second["git"].as_array().unwrap().iter().any(|link| link["kind"] == "branch"));
        assert!(!shelf.lock().unwrap().requests.iter().any(|request| request.contains("/commits")));

        // Unlinking removes everything that came from the repository.
        ada.call("DELETE", &format!("/repositories/{id}"), json!(null)).await;
        let first = ada.get("/items/by-key/WEB-1").await;
        assert_eq!(first["git"], json!([]));
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn merging_moves_the_work_a_pull_request_is_for() {
    let (address, shelf) = git_server().await;
    shelf.lock().unwrap().pulls = vec![pull(3, "WEB-3 old work", "x", Some("2020-01-01T00:00:00Z"))];
    let server = Server::new();
    let ada = server.set_up().await;
    let git = prepare(&ada, "forgejo", &address).await;
    let (backlog, finished) = (state_named(&ada, "Backlog").await, state_named(&ada, "Done").await);
    let link = json!({ "server_id": git, "name": "Ada/Rack", "token": TOKEN, "merged_state_id": finished });
    let id = ada.call("POST", "/projects/1/repositories", link).await["id"].clone();
    let check = format!("/repositories/{id}/check");
    let state = async |key: &str| ada.get(&format!("/items/by-key/{key}")).await["state_id"].clone();

    // A merge from before the link leaves work alone, and so does an open pull request.
    shelf.lock().unwrap().pulls.insert(0, pull(8, "Build it", "web-2-build", None));
    ada.call("POST", &check, json!(null)).await;
    assert_eq!((state("WEB-2").await, state("WEB-3").await), (json!(backlog), json!(backlog)));

    shelf.lock().unwrap().pulls[0] = pull(8, "Build it", "web-2-build", Some("2030-02-01T00:00:00Z"));
    ada.call("POST", &check, json!(null)).await;
    // WEB-1 is only mentioned in the description, so it stays where it was.
    assert_eq!((state("WEB-2").await, state("WEB-1").await), (json!(finished), json!(backlog)));
    let item = ada.get("/items/by-key/WEB-2").await;
    assert_eq!(item["activity"][0]["user_name"], "Pull request #8");
    assert_eq!(item["git"][0]["status"], "merged");
    // Ada made the link, but didn't make this change, so it is news to Ada too.
    let news = ada.get("/notifications?unread=true").await;
    assert_eq!((&news[0]["made_by"], &news[0]["field"]), (&json!("Pull request #8"), &json!("state_id")));

    // Someone who reopens the work isn't overruled by the next check.
    ada.call("PATCH", &format!("/items/{}", item["id"]), json!({ "state_id": backlog })).await;
    ada.call("POST", &check, json!(null)).await;
    assert_eq!(state("WEB-2").await, json!(backlog));
}

#[tokio::test(flavor = "multi_thread")]
async fn problems_are_shown_and_clear_themselves() {
    let (address, shelf) = git_server().await;
    let server = Server::new();
    let ada = server.set_up().await;
    let git = prepare(&ada, "forgejo", &address).await;
    let link = json!({ "server_id": git, "name": "Ada/Rack", "token": TOKEN });
    let id = ada.call("POST", "/projects/1/repositories", link).await["id"].clone();
    let problem = async || {
        ada.call("POST", &format!("/repositories/{id}/check"), json!(null)).await;
        ada.get("/projects/1/repositories").await[0]["problem"].clone()
    };
    assert_eq!(problem().await, json!(null));
    ada.call("PATCH", &format!("/repositories/{id}"), json!({ "token": "wrong" })).await;
    assert!(problem().await.as_str().unwrap().contains("wasn't found"));
    ada.call("PATCH", &format!("/repositories/{id}"), json!({ "token": TOKEN })).await;
    assert_eq!(problem().await, json!(null));
    // Leaving the token out keeps it.
    ada.call("PATCH", &format!("/repositories/{id}"), json!({ "merged_state_id": null })).await;
    assert_eq!(problem().await, json!(null));
    drop(shelf);

    // Nothing listens on this address.
    let nowhere = json!({ "name": "Nowhere", "kind": "forgejo", "address": "http://127.0.0.1:1" });
    let nowhere = ada.call("POST", "/git-servers", nowhere).await["id"].clone();
    let link = json!({ "server_id": nowhere, "name": "ada/rack" });
    let (status, body) = ada.try_call("POST", "/projects/1/repositories", link).await;
    assert_eq!(status, 422);
    assert!(body["error"].as_str().unwrap().contains("couldn't reach"), "{body}");
}

#[tokio::test(flavor = "multi_thread")]
async fn only_the_right_people_can_change_git_settings() {
    let (address, _shelf) = git_server().await;
    let server = Server::new();
    let ada = server.set_up().await;
    let git = prepare(&ada, "forgejo", &address).await;
    let bob_id = ada.add_person("Bob", &json!({ "id": 1 }), "member").await;
    ada.add_person("Eve", &ada.project("OPS").await, "admin").await;
    let (bob, eve) = (server.sign_in("bob@example.com").await, server.sign_in("eve@example.com").await);
    let link = json!({ "server_id": git, "name": "Ada/Rack", "token": TOKEN });
    let id = ada.call("POST", "/projects/1/repositories", link.clone()).await["id"].clone();
    let fields = json!({ "name": "Mine", "kind": "github", "address": "https://git.example.com" });
    assert_eq!(bob.try_call("POST", "/git-servers", fields.clone()).await.0, 403);
    assert_eq!(eve.try_call("GET", "/projects/1/repositories", json!(null)).await.0, 404);
    bob.get("/projects/1/repositories").await;
    bob.call("POST", &format!("/repositories/{id}/check"), json!(null)).await;
    assert_eq!(bob.try_call("POST", "/projects/1/repositories", link).await.0, 403);
    assert_eq!(bob.try_call("DELETE", &format!("/repositories/{id}"), json!(null)).await.0, 403);
    // A project admin still can't add servers.
    ada.call("PUT", &format!("/projects/1/members/{bob_id}"), json!({ "role": "admin" })).await;
    assert_eq!(bob.try_call("POST", "/git-servers", fields).await.0, 403);
    bob.call("PATCH", &format!("/repositories/{id}"), json!({ "token": TOKEN })).await;

    assert_eq!(ada.try_call("DELETE", &format!("/git-servers/{git}"), json!(null)).await.0, 409);
    for address in
        ["git.example.com", "file:///etc/passwd", "https://", "https://ada:pw@example.com", "https://a.com/?x"]
    {
        let fields = json!({ "name": "Bad", "kind": "forgejo", "address": address });
        assert_eq!(ada.try_call("POST", "/git-servers", fields).await.0, 422, "{address}");
    }
    let fields = json!({ "name": "Bad", "kind": "forgejo", "address": "https://a.com", "certificate": "nonsense" });
    assert_eq!(ada.try_call("POST", "/git-servers", fields).await.0, 422);
}

#[tokio::test(flavor = "multi_thread")]
async fn branches_can_be_created_from_work_items() {
    for (kind, path, body) in [
        (
            "forgejo",
            "api/v1/repos/Ada/Rack/branches",
            json!({ "new_branch_name": "WEB-2-build", "old_branch_name": "main" }),
        ),
        ("github", "api/v3/repos/Ada/Rack/git/refs", json!({ "ref": "refs/heads/WEB-2-build", "sha": "aaa" })),
    ] {
        let (address, shelf) = git_server().await;
        let server = Server::new();
        let ada = server.set_up().await;
        let git = prepare(&ada, kind, &address).await;
        ada.add_person("Eve", &json!({ "id": 1 }), "viewer").await;
        let eve = server.sign_in("eve@example.com").await;
        let link = json!({ "server_id": git, "name": "Ada/Rack", "token": TOKEN });
        let id = ada.call("POST", "/projects/1/repositories", link).await["id"].clone();
        // Linking starts a check of its own, which may have to wait its turn behind other tests. Let it finish,
        // as the stand-in server never lists new branches, so a late check would take them away again.
        while ada.get("/projects/1/repositories").await[0]["checked_at"].is_null() {
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
        let item = ada.get("/items/by-key/WEB-2").await;
        let create = format!("/items/{}/branch", item["id"]);
        let named = |name: &str| json!({ "repository_id": id, "name": name });

        ada.call("POST", &create, named("WEB-2-build")).await;
        assert_eq!(shelf.lock().unwrap().created, [(path.to_owned(), body)]);
        let item = ada.get("/items/by-key/WEB-2").await;
        assert_eq!(item["git"][0]["ref"], "WEB-2-build");

        // The name must lead back to this work item, and be one that Git allows.
        for (name, why) in [("WEB-1-build", "Keep WEB-2"), ("WEB-2 build", "no spaces"), ("WEB-2-taken", "already")] {
            ada.refused("POST", &create, named(name), StatusCode::UNPROCESSABLE_ENTITY, why).await;
        }
        eve.refused("POST", &create, named("WEB-2-x"), StatusCode::FORBIDDEN, "member").await;
        // Another project's repository can't be used.
        let elsewhere = ada.item(&ada.project("OPS").await, json!({ "title": "Other" })).await;
        let path = format!("/items/{}/branch", elsewhere["id"]);
        ada.refused("POST", &path, named("OPS-1-x"), StatusCode::NOT_FOUND, "repository").await;

        // A branch created while a check is under way isn't lost when the check finishes.
        shelf.lock().unwrap().is_slow = true;
        let asked_before = shelf.lock().unwrap().requests.len();
        let check = format!("/repositories/{id}/check");
        let create_soon = async {
            // The check may have to wait its turn behind other tests, so look for its question rather than guess.
            while !shelf.lock().unwrap().requests[asked_before..].iter().any(|asked| asked.contains("/branches")) {
                tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            }
            ada.call("POST", &create, named("WEB-2-during")).await;
        };
        tokio::join!(ada.call("POST", &check, json!(null)), create_soon);
        shelf.lock().unwrap().is_slow = false;
        let item = ada.get("/items/by-key/WEB-2").await;
        assert!(item["git"].to_string().contains("WEB-2-during"), "{}", item["git"]);

        // A token that can only read says so, and so does having none.
        let token = format!("read-only-{TOKEN}");
        ada.call("PATCH", &format!("/repositories/{id}"), json!({ "token": token })).await;
        ada.refused("POST", &create, named("WEB-2-x"), StatusCode::UNPROCESSABLE_ENTITY, "can't create branches").await;
        ada.call("PATCH", &format!("/repositories/{id}"), json!({ "token": "" })).await;
        ada.refused("POST", &create, named("WEB-2-x"), StatusCode::UNPROCESSABLE_ENTITY, "needs an access token").await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn open_pull_requests_show_whether_their_checks_passed() {
    for kind in ["forgejo", "github"] {
        let (address, shelf) = git_server().await;
        let at = |head: &str, merged: Option<&str>| {
            let mut pull = pull(7, "WEB-1 Fit it", "x", merged);
            pull["head"]["sha"] = json!(head);
            pull
        };
        let checks = |list: &[(&str, &str, &str)]| {
            let runs: Vec<Value> = list
                .iter()
                .map(|(name, status, end)| json!({ "name": name, "status": status, "conclusion": end }))
                .collect();
            json!({ "check_runs": runs, "workflow_runs": runs })
        };
        shelf.lock().unwrap().pulls = vec![at("aaa", None)];
        let server = Server::new();
        let ada = server.set_up().await;
        let git = prepare(&ada, kind, &address).await;
        let link = json!({ "server_id": git, "name": "Ada/Rack", "token": TOKEN });
        // Nothing answers about builds yet, which doesn't stop the other news.
        let id = ada.call("POST", "/projects/1/repositories", link).await["id"].clone();
        let build = async || {
            ada.call("POST", &format!("/repositories/{id}/check"), json!(null)).await;
            let link = ada.get("/items/by-key/WEB-1").await["git"][0].clone();
            (link["build"].clone(), link["build_detail"].clone())
        };
        assert_eq!(build().await.0, json!(null));
        let repository = ada.get("/projects/1/repositories").await[0].clone();
        assert_eq!(repository["problem"], json!(null));
        assert!(repository["build_problem"].is_string());

        let statuses = if kind == "github" {
            // Two checks, and a note from another program.
            shelf.lock().unwrap().builds.insert(
                "/commits/aaa/check-runs".into(),
                checks(&[("test", "completed", "success"), ("docker", "in_progress", "")]),
            );
            json!({ "statuses": [{ "context": "lint", "state": "success" }] })
        } else {
            json!({ "statuses": [
                { "context": "test", "status": "success" }, { "context": "docker", "status": "pending" },
                { "context": "lint", "status": "success" }] })
        };
        shelf.lock().unwrap().builds.insert("/commits/aaa/status".into(), statuses);
        assert_eq!(build().await, (json!("running"), json!("2 of 3 finished")));
        assert_eq!(ada.get("/projects/1/repositories").await[0]["build_problem"], json!(null));

        // A newer commit starts again. Where a token can't read checks, GitHub's own actions are used.
        if kind == "github" {
            let mut shelf = shelf.lock().unwrap();
            shelf.builds.insert("/commits/bbb/check-runs".into(), json!(null));
            shelf.builds.insert(
                "/actions/runs".into(),
                checks(&[("test", "completed", "failure"), ("docker", "completed", "success")]),
            );
        } else {
            let failed = json!({ "statuses": [{ "context": "test", "status": "failure" }, { "context": "docker", "status": "success" }] });
            shelf.lock().unwrap().builds.insert("/commits/bbb/status".into(), failed);
        }
        shelf.lock().unwrap().pulls = vec![at("bbb", None)];
        assert_eq!(build().await, (json!("failed"), json!("test")));

        // Once it is merged, the checks no longer matter.
        shelf.lock().unwrap().pulls = vec![at("bbb", Some("2030-02-01T00:00:00Z"))];
        assert_eq!(build().await.0, json!(null));
    }
}
