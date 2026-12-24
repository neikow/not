//! The MCP endpoint, driven through the router in-process as an agent would, with a paired device
//! seeing what the tools change.

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use http_body_util::BodyExt;
use not_core::{Store, SyncClient};
use not_server::AppState;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tower::ServiceExt;

const TODAY: &str = "2026-11-08";

fn today() -> not_core::date::Date {
    not_core::date::Date::parse(TODAY).unwrap()
}

/// An agent with its token, and a phone synced with the same server.
struct Setup {
    state: AppState,
    token: String,
    phone: Store,
    client: SyncClient,
}

impl Setup {
    async fn new() -> Self {
        let state = AppState::in_memory().unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let router = not_server::router(state.clone());
        tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        let code = state.create_pairing_code().unwrap().code;
        let client = SyncClient::from_credentials(&SyncClient::pair(&base, &code, "Phone").await.unwrap());
        Self {
            token: client.add_agent("Agent").await.unwrap().token,
            state,
            phone: Store::open_in_memory().unwrap(),
            client,
        }
    }

    async fn sync(&self) {
        self.client.sync(&self.phone).await.unwrap();
    }

    async fn send(&self, headers: &[(&str, &str)], body: String) -> (StatusCode, Value) {
        let mut request = Request::post("/mcp")
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::ACCEPT, "application/json, text/event-stream");
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        let response = not_server::router(self.state.clone())
            .oneshot(request.body(Body::from(body)).unwrap())
            .await
            .unwrap();
        let status = response.status();
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        (status, serde_json::from_slice(&bytes).unwrap_or(Value::Null))
    }

    /// A request of a client with a handshake.
    async fn legacy(&self, method: &str, params: Value) -> (StatusCode, Value) {
        let bearer = format!("Bearer {}", self.token);
        self.send(
            &[("authorization", &bearer), ("mcp-protocol-version", "2025-11-25")],
            json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params }).to_string(),
        )
        .await
    }

    /// A request in the current protocol, with `headers` on top of the token.
    async fn modern(
        &self,
        headers: &[(&str, &str)],
        method: &str,
        version: &str,
        mut params: Value,
    ) -> (StatusCode, Value) {
        params["_meta"] = json!({
            "io.modelcontextprotocol/protocolVersion": version,
            "io.modelcontextprotocol/clientCapabilities": {},
        });
        let bearer = format!("Bearer {}", self.token);
        let mut all = vec![("authorization", bearer.as_str())];
        all.extend(headers);
        self.send(
            &all,
            json!({ "jsonrpc": "2.0", "id": "a", "method": method, "params": params }).to_string(),
        )
        .await
    }

    async fn outcome(&self, tool: &str, arguments: Value) -> (bool, String) {
        let (status, body) = self
            .legacy("tools/call", json!({ "name": tool, "arguments": arguments }))
            .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        let result = &body["result"];
        (
            result["isError"].as_bool().unwrap(),
            result["content"][0]["text"].as_str().unwrap().to_owned(),
        )
    }

    async fn call(&self, tool: &str, arguments: Value) -> Value {
        let (failed, text) = self.outcome(tool, arguments).await;
        assert!(!failed, "{tool}: {text}");
        serde_json::from_str(&text).unwrap()
    }

    /// What a tool that must fail says.
    async fn refused(&self, tool: &str, arguments: Value) -> String {
        let (failed, text) = self.outcome(tool, arguments).await;
        assert!(failed, "{tool} went through: {text}");
        text
    }
}

fn id(value: &Value) -> &str {
    value["id"].as_str().unwrap()
}

// ---- protocol ------------------------------------------------------------------------------------

#[tokio::test]
async fn only_agents_with_a_live_token_get_in() {
    let s = Setup::new().await;
    let ping = json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" }).to_string();
    let bearer = format!("Bearer {}", s.token);

    assert_eq!(s.send(&[], ping.clone()).await.0, StatusCode::UNAUTHORIZED);
    let (status, _) = s.send(&[("authorization", "Bearer nope")], ping.clone()).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let cookie = format!("not_session={}", s.token);
    let (status, _) = s.send(&[("cookie", &cookie)], ping.clone()).await;
    assert_eq!(
        status,
        StatusCode::UNAUTHORIZED,
        "a browser's cookie isn't enough"
    );
    let (status, _) = s
        .send(
            &[("authorization", &bearer), ("origin", "https://evil.example")],
            ping.clone(),
        )
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "no web pages");

    assert_eq!(
        s.send(&[("authorization", &bearer)], ping.clone()).await.0,
        StatusCode::OK
    );
    let agent = s
        .state
        .devices()
        .unwrap()
        .into_iter()
        .find(|d| d.name == "Agent")
        .unwrap();
    s.state.revoke(agent.id).unwrap();
    assert_eq!(
        s.send(&[("authorization", &bearer)], ping).await.0,
        StatusCode::UNAUTHORIZED
    );
}

/// A fresh directory with the server database path in it, removed when dropped.
struct Dir(std::path::PathBuf);

impl Dir {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("not-mcp-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
    fn db(&self) -> std::path::PathBuf {
        self.0.join("not.db")
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// What `token` gets at the sync API and at `/mcp`.
async fn access(state: &AppState, token: &str) -> (StatusCode, StatusCode) {
    let bearer = format!("Bearer {token}");
    let api = Request::get("/v1/devices").header("authorization", &bearer);
    let mcp = Request::post("/mcp").header("authorization", &bearer);
    let ping = json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" }).to_string();
    let send = async |request: Request<Body>| {
        let response = not_server::router(state.clone()).oneshot(request).await;
        response.unwrap().status()
    };
    (
        send(api.body(Body::empty()).unwrap()).await,
        send(mcp.body(Body::from(ping)).unwrap()).await,
    )
}

/// Agents added with 0.6.1 are among them, stored as any device: they keep what they had.
#[tokio::test]
async fn devices_from_before_agents_were_told_apart_keep_their_access() {
    // Plain, encrypted, and encrypted by the same start that brings the table up to date.
    for (name, made_with, opened_with) in [
        ("plain", None, None),
        ("key", Some("k3y"), Some("k3y")),
        ("new-key", None, Some("k3y")),
    ] {
        let dir = Dir::new(name);
        let db = rusqlite::Connection::open(dir.db()).unwrap();
        if let Some(key) = made_with {
            db.pragma_update(None, "key", key).unwrap();
        }
        // The table as 0.6.1 made it.
        db.execute_batch(
            "CREATE TABLE device (
                id           INTEGER PRIMARY KEY AUTOINCREMENT,
                name         TEXT NOT NULL,
                token_hash   BLOB NOT NULL UNIQUE,
                created_at   INTEGER NOT NULL,
                last_seen_at INTEGER
            );",
        )
        .unwrap();
        db.execute(
            "INSERT INTO device (name, token_hash, created_at) VALUES ('Phone', ?1, 1)",
            [Sha256::digest(b"phone-token").to_vec()],
        )
        .unwrap();
        drop(db);

        let state = AppState::open_with_key(dir.db(), opened_with).unwrap();
        let both = (StatusCode::OK, StatusCode::OK);
        assert_eq!(access(&state, "phone-token").await, both, "{name}");
        let request = Request::post("/v1/agents")
            .header("authorization", "Bearer phone-token")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(r#"{"name":"Agent"}"#))
            .unwrap();
        let response = not_server::router(state.clone()).oneshot(request).await.unwrap();
        let body = response.into_body().collect().await.unwrap().to_bytes();
        let agent: Value = serde_json::from_slice(&body).unwrap();
        let agent = agent["token"].as_str().unwrap();
        let mcp_only = (StatusCode::FORBIDDEN, StatusCode::OK);
        assert_eq!(access(&state, agent).await, mcp_only, "{name}");
        drop(state);

        let again = AppState::open_with_key(dir.db(), opened_with).unwrap();
        assert_eq!(access(&again, "phone-token").await, both, "{name}, reopened");
        assert_eq!(access(&again, agent).await, mcp_only, "{name}, reopened");
    }
}

#[tokio::test]
async fn the_command_line_adds_lists_and_revokes_agents() {
    let dir = Dir::new("cli");
    let run = |args: &[&str]| {
        let out = std::process::Command::new(env!("CARGO_BIN_EXE_not-server"))
            .args(args)
            .env("NOT_DB", dir.db())
            .env_remove("NOT_DB_KEY")
            .env_remove("NOT_DB_KEY_FILE")
            .env_remove("NOT_PUBLIC_URL")
            .output()
            .unwrap();
        assert!(out.status.success(), "{args:?}: {out:?}");
        String::from_utf8(out.stdout).unwrap()
    };
    let said = run(&["mcp", "https://not.example", "Claude Code"]);
    let token = said.split("Bearer ").nth(1).unwrap().split('"').next().unwrap();
    let state = AppState::open(dir.db()).unwrap();
    assert_eq!(
        access(&state, token).await,
        (StatusCode::FORBIDDEN, StatusCode::OK)
    );
    let code = state.create_pairing_code().unwrap().code;
    state.pair_throttled(&code, "Phone", 0).unwrap();

    let listed = run(&["devices"]);
    let kind = |name: &str| {
        let line = listed.lines().find(|l| l.contains(name)).unwrap();
        line.split(name)
            .nth(1)
            .unwrap()
            .split_whitespace()
            .next()
            .unwrap()
    };
    assert_eq!(
        (kind("Claude Code"), kind("Phone")),
        ("agent", "device"),
        "{listed}"
    );

    let id = state.devices().unwrap()[0].id.to_string();
    run(&["revoke", &id]);
    let gone = (StatusCode::UNAUTHORIZED, StatusCode::UNAUTHORIZED);
    assert_eq!(access(&state, token).await, gone);
}

#[tokio::test]
async fn clients_with_a_handshake() {
    let s = Setup::new().await;
    let hello = |version: &str| json!({ "protocolVersion": version, "capabilities": {}, "clientInfo": { "name": "t", "version": "1" } });
    let (status, body) = s.legacy("initialize", hello("2025-06-18")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["result"]["protocolVersion"], "2025-06-18");
    assert!(body["result"]["capabilities"]["tools"].is_object());
    assert!(body["result"]["instructions"].as_str().unwrap().contains("today"));
    let (_, body) = s.legacy("initialize", hello("2024-11-05")).await;
    assert_eq!(
        body["result"]["protocolVersion"], "2025-11-25",
        "the newest it has"
    );

    let bearer = format!("Bearer {}", s.token);
    let note = json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }).to_string();
    let (status, body) = s.send(&[("authorization", &bearer)], note).await;
    assert_eq!((status, body), (StatusCode::ACCEPTED, Value::Null));

    let (status, body) = s.legacy("resources/list", json!({})).await;
    assert_eq!((status, &body["error"]["code"]), (StatusCode::OK, &json!(-32601)));
    let (_, body) = s.legacy("tools/call", json!({ "name": "nope" })).await;
    assert_eq!(body["error"]["code"], -32602);
    let (status, body) = s.send(&[("authorization", &bearer)], "{".into()).await;
    assert_eq!(
        (status, &body["error"]["code"]),
        (StatusCode::BAD_REQUEST, &json!(-32700))
    );

    let get = Request::get("/mcp")
        .header("authorization", &bearer)
        .body(Body::empty())
        .unwrap();
    let response = not_server::router(s.state.clone()).oneshot(get).await.unwrap();
    assert_eq!(
        response.status(),
        StatusCode::METHOD_NOT_ALLOWED,
        "no stream to open"
    );
}

/// A stack overflow would end the test process, and the server with it, rather than fail one request.
#[tokio::test]
async fn json_nested_past_the_limit_gets_an_answer() {
    let s = Setup::new().await;
    let bearer = format!("Bearer {}", s.token);
    let mut params = "1".to_owned();
    for _ in 0..200 {
        let nested = format!("{}{params}{}", "[".repeat(120), "]".repeat(120));
        let nested = nested.replace('\\', "\\u005c").replace('"', "\\u0022");
        params = format!(r#"{{"$serde_json::private::RawValue":"{nested}"}}"#);
    }
    let body = format!(r#"{{"jsonrpc":"2.0","id":1,"method":"ping","params":{params}}}"#);
    let (status, body) = s.send(&[("authorization", &bearer)], body).await;
    assert_eq!(
        (status, &body["error"]["code"]),
        (StatusCode::BAD_REQUEST, &json!(-32700))
    );
}

#[tokio::test]
async fn clients_of_the_current_protocol() {
    const NOW: &str = "2026-07-28";
    let s = Setup::new().await;
    let headers = |method| [("mcp-protocol-version", NOW), ("mcp-method", method)];

    let (status, body) = s
        .modern(&headers("server/discover"), "server/discover", NOW, json!({}))
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let result = &body["result"];
    assert_eq!(result["resultType"], "complete");
    assert_eq!(result["supportedVersions"][0], NOW);
    assert!(result["ttlMs"].is_number() && result["cacheScope"] == "private");
    assert_eq!(
        result["_meta"]["io.modelcontextprotocol/serverInfo"]["name"],
        "not"
    );

    let call = json!({ "name": "list_task_lists", "arguments": {} });
    let mut with_name = headers("tools/call").to_vec();
    with_name.push(("mcp-name", "list_task_lists"));
    let (status, body) = s.modern(&with_name, "tools/call", NOW, call.clone()).await;
    assert_eq!(
        (status, &body["result"]["isError"]),
        (StatusCode::OK, &json!(false))
    );
    assert_eq!(body["result"]["resultType"], "complete");

    // The headers must say what the body does.
    let mismatch = (StatusCode::BAD_REQUEST, json!(-32020));
    let (status, body) = s
        .modern(&headers("tools/call"), "tools/call", NOW, call.clone())
        .await;
    assert_eq!((status, body["error"]["code"].clone()), mismatch, "no name");
    let mut other = headers("tools/call").to_vec();
    other.push(("mcp-name", "delete"));
    let (status, body) = s.modern(&other, "tools/call", NOW, call).await;
    assert_eq!((status, body["error"]["code"].clone()), mismatch, "another name");
    let (status, body) = s.modern(&headers("ping"), "tools/list", NOW, json!({})).await;
    assert_eq!(
        (status, body["error"]["code"].clone()),
        mismatch,
        "another method"
    );

    let (status, body) = s
        .modern(
            &[("mcp-protocol-version", "1900-01-01")],
            "tools/list",
            "1900-01-01",
            json!({}),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["error"]["code"], -32022);
    assert_eq!(body["error"]["data"]["supported"][0], NOW);

    let (status, body) = s.modern(&headers("ping"), "ping", NOW, json!({})).await;
    assert_eq!(
        (status, &body["error"]["code"]),
        (StatusCode::NOT_FOUND, &json!(-32601))
    );
}

#[tokio::test]
async fn tools_describe_themselves() {
    let s = Setup::new().await;
    let (_, body) = s.legacy("tools/list", json!({})).await;
    let tools = body["result"]["tools"].as_array().unwrap();
    let mut names: Vec<&str> = tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
    for tool in tools {
        let schema = &tool["inputSchema"];
        assert_eq!(schema["type"], "object");
        assert_eq!(schema["additionalProperties"], false);
        for required in schema["required"].as_array().unwrap() {
            assert!(
                schema["properties"][required.as_str().unwrap()].is_object(),
                "{tool}"
            );
        }
        // Each refuses a field it doesn't have, rather than leaving the agent to think it worked.
        let text = s
            .refused(tool["name"].as_str().unwrap(), json!({ "bogus": 1 }))
            .await;
        assert!(text.contains("bogus") || text.contains("missing field"), "{text}");
    }
    names.sort_unstable();
    names.dedup();
    assert_eq!(names.len(), tools.len(), "names are unique");
    let hint = |name: &str, hint: &str| {
        tools.iter().find(|t| t["name"] == name).unwrap()["annotations"][hint].clone()
    };
    assert_eq!(hint("list_tasks", "readOnlyHint"), true);
    assert_eq!(hint("add_task", "destructiveHint"), false);
    assert_eq!(hint("delete", "destructiveHint"), true);
}

// ---- tasks ---------------------------------------------------------------------------------------

#[tokio::test]
async fn tasks_are_added_changed_and_completed() {
    let s = Setup::new().await;
    let added = s
        .call(
            "add_task",
            json!({
                "title": "Read \"Tomorrow\" by mon", "notes": "ch. 3", "start": "2026-11-10", "time": "18:30",
                "repeat": "every 2 weeks", "priority": "high", "tags": ["#Books"], "subtasks": ["Buy it"],
                "today": TODAY,
            }),
        )
        .await;
    assert_eq!(added["title"], "Read \"Tomorrow\" by mon", "not parsed");
    assert_eq!(
        (&added["start"], &added["time"]),
        (&json!("2026-11-10"), &json!("18:30"))
    );
    assert_eq!(added["priority"], "high");
    assert_eq!(added["subtasks"][0]["title"], "Buy it");

    s.sync().await;
    let task = s.phone.task_by_id(id(&added)).unwrap();
    assert_eq!((task.notes.as_str(), task.priority), ("ch. 3", 3));
    assert_eq!(task.tags, ["books"]);
    assert!(task.repeat.unwrap().contains("INTERVAL=2"));

    // The phone changes the title; the agent, only what it says.
    s.phone.rename(id(&added), "Read it").unwrap();
    s.sync().await;
    let updated = s
        .call(
            "update_task",
            json!({
                "id": id(&added), "time": null, "repeat": null, "deadline": "2026-11-20", "priority": "none",
                "notes": "ch. 4", "add_tags": ["home"], "remove_tags": ["books"], "today": TODAY,
            }),
        )
        .await;
    assert_eq!(updated["replaced_notes"], "ch. 3");
    s.sync().await;
    let task = s.phone.task_by_id(id(&added)).unwrap();
    assert_eq!(task.title, "Read it");
    assert_eq!((task.start.as_deref(), task.time), (Some("2026-11-10"), None));
    assert_eq!(
        (task.deadline.as_deref(), task.repeat),
        (Some("2026-11-20"), None)
    );
    assert_eq!(
        (task.priority, task.tags, task.notes.as_str()),
        (0, vec!["home".to_owned()], "ch. 4")
    );

    let done = s
        .call("complete_tasks", json!({ "ids": [id(&added)], "today": TODAY }))
        .await;
    assert!(done["tasks"][0]["completed_at"].as_str().unwrap().ends_with('Z'));
    s.sync().await;
    assert!(s.phone.task_by_id(id(&added)).unwrap().completed_at.is_some());
    s.call(
        "complete_tasks",
        json!({ "ids": [id(&added)], "completed": false }),
    )
    .await;
    s.sync().await;
    assert!(s.phone.task_by_id(id(&added)).unwrap().completed_at.is_none());
}

#[tokio::test]
async fn a_month_end_repeat_keeps_its_day_when_an_agent_edits_it() {
    let s = Setup::new().await;
    let added = s
        .call(
            "add_task",
            json!({ "title": "Rent", "start": "2027-01-31", "repeat": "every month", "today": TODAY }),
        )
        .await;
    let complete = json!({ "ids": [id(&added)], "today": "2027-01-31" });
    let done = s.call("complete_tasks", complete).await;
    let task = &done["tasks"][0];
    assert_eq!(task["start"], "2027-02-28");
    // What it read, sent back.
    s.call(
        "update_task",
        json!({ "id": id(&added), "start": task["start"], "repeat": task["repeat"], "time": "09:00", "today": TODAY }),
    )
    .await;
    let complete = json!({ "ids": [id(&added)], "today": "2027-02-28" });
    let done = s.call("complete_tasks", complete).await;
    assert_eq!(done["tasks"][0]["start"], "2027-03-31");
}

#[tokio::test]
async fn lists_show_the_tasks_the_apps_would() {
    let s = Setup::new().await;
    let groceries = s.phone.create_view("Groceries", "#groceries").unwrap();
    s.phone.add_task(&groceries, "milk", today()).unwrap();
    s.phone.add_task("today", "call mum", today()).unwrap();
    s.sync().await;

    let lists = s.call("list_task_lists", json!({ "today": TODAY })).await;
    let list = lists["lists"]
        .as_array()
        .unwrap()
        .iter()
        .find(|l| l["title"] == "Groceries")
        .unwrap();
    assert_eq!((id(list), &list["open"]), (groceries.as_str(), &json!(1)));
    assert_eq!(lists["tags"][0]["tag"], "#groceries");

    let titles = |v: &Value| -> Vec<String> {
        v["tasks"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["title"].as_str().unwrap().to_owned())
            .collect()
    };
    assert_eq!(
        titles(&s.call("list_tasks", json!({ "today": TODAY })).await),
        ["call mum"]
    );
    let bread = s
        .call(
            "add_task",
            json!({ "title": "bread", "list": groceries, "today": TODAY }),
        )
        .await;
    s.call("add_task", json!({ "title": "rye", "parent_id": id(&bread) }))
        .await;
    let shown = s
        .call("list_tasks", json!({ "list": "#groceries", "today": TODAY }))
        .await;
    assert_eq!(titles(&shown), ["bread", "rye", "milk"]);
    assert_eq!(shown["tasks"][1]["depth"], 1);
    let shown = s
        .call(
            "list_tasks",
            json!({ "list": groceries, "today": TODAY, "limit": 1 }),
        )
        .await;
    assert_eq!((titles(&shown).len(), &shown["left_out"]), (1, &json!(2)));

    // Out from under its parent and it keeps the tag it had through it.
    let rye = &s.call("get_task", json!({ "id": id(&bread) })).await["subtasks"][0];
    let out = s
        .call("update_task", json!({ "id": id(rye), "parent_id": null }))
        .await;
    assert_eq!(
        (&out["parent_id"], &out["tags"][0]),
        (&Value::Null, &json!("groceries"))
    );
    s.call("update_task", json!({ "id": id(rye), "parent_id": id(&bread) }))
        .await;
    let text = s
        .refused("update_task", json!({ "id": id(&bread), "parent_id": id(rye) }))
        .await;
    assert!(text.contains("under itself"), "{text}");
}

#[tokio::test]
async fn a_plan_is_added_in_one_call() {
    let s = Setup::new().await;
    let trip = s.call("add_task", json!({ "title": "Trip" })).await;
    let added = s
        .call(
            "add_tasks",
            json!({
                "tasks": [
                    { "title": "Pack\ntoday", "list": "today", "tags": ["home"], "subtasks": [
                        { "title": "Clothes", "priority": "high", "notes": "warm", "subtasks": [{ "title": "Socks" }] },
                        { "title": "Passport", "deadline": "2026-11-20" },
                    ] },
                    { "title": "Book hotel", "parent_id": id(&trip), "start": "2026-11-10", "time": "18:30" },
                    { "title": "Rest" },
                ],
                "today": TODAY,
            }),
        )
        .await;
    let rows = added["tasks"].as_array().unwrap();
    let shown: Vec<_> = rows
        .iter()
        .map(|t| (t["title"].as_str().unwrap(), t["depth"].as_u64().unwrap_or(0)))
        .collect();
    assert_eq!(
        shown,
        [
            ("Pack today", 0),
            ("Clothes", 1),
            ("Socks", 2),
            ("Passport", 1),
            ("Book hotel", 0),
            ("Rest", 0)
        ]
    );
    assert_eq!(
        (&rows[0]["start"], &rows[0]["tags"][0]),
        (&json!(TODAY), &json!("home"))
    );
    assert_eq!(
        (&rows[1]["priority"], &rows[1]["has_notes"]),
        (&json!("high"), &json!(true))
    );
    assert_eq!(rows[3]["deadline"], "2026-11-20");
    assert_eq!(
        (&rows[4]["parent_id"], &rows[4]["time"]),
        (&trip["id"], &json!("18:30"))
    );

    s.sync().await;
    for row in rows {
        assert_eq!(
            s.phone.task_by_id(id(row)).unwrap().title,
            row["title"].as_str().unwrap()
        );
    }
}

#[tokio::test]
async fn one_refused_task_adds_none_and_says_which() {
    let s = Setup::new().await;
    let good = json!({ "title": "good" });
    for (bad, says) in [
        (json!({ "title": " " }), "tasks[1]: A task needs a title"),
        (json!({}), "tasks[1]: Invalid arguments: missing field `title`"),
        (json!("just text"), "tasks[1]: Invalid arguments"),
        (
            json!({ "title": "x", "start": "soon" }),
            "tasks[1]: “soon” isn't a date",
        ),
        (json!({ "title": "x", "list": "nope" }), "tasks[1]: "),
        (json!({ "title": "x", "parent_id": "7@7" }), "Look it up again"),
        (json!({ "title": "x", "today": TODAY }), "unknown field `today`"),
        (
            json!({ "title": "x", "subtasks": "y" }),
            "tasks[1]: subtasks must be",
        ),
        (
            json!({ "title": "x", "subtasks": ["y"] }),
            "tasks[1].subtasks[0]: ",
        ),
        (
            json!({ "title": "x", "subtasks": [{ "title": "y", "subtasks": [{ "title": "z" }, { "title": "z", "priority": "urgent" }] }] }),
            "tasks[1].subtasks[0].subtasks[1]: “urgent” isn't a priority",
        ),
        (
            json!({ "title": "x", "subtasks": [{ "title": "y", "list": "today" }] }),
            "tasks[1].subtasks[0]: Invalid arguments: unknown field `list`",
        ),
    ] {
        let text = s.refused("add_tasks", json!({ "tasks": [good, bad] })).await;
        assert!(text.contains(says), "{text}");
        assert!(text.ends_with("Nothing was added."), "{text}");
    }
    s.refused("add_tasks", json!({ "tasks": [] })).await;
    let parent = |n: usize| json!({ "title": "p", "subtasks": vec![good.clone(); n] });
    let text = s
        .refused("add_tasks", json!({ "tasks": [parent(50), parent(49)] }))
        .await;
    assert!(text.contains("101") && text.contains("at most 100"), "{text}");
    let found = s.call("search", json!({ "query": "good" })).await;
    assert_eq!(found["tasks"].as_array().unwrap().len(), 0);

    let added = s
        .call("add_tasks", json!({ "tasks": [parent(50), parent(48)] }))
        .await;
    assert_eq!(added["tasks"].as_array().unwrap().len(), 100);
}

#[tokio::test]
async fn a_bad_field_changes_nothing() {
    let s = Setup::new().await;
    let task = s.call("add_task", json!({ "title": "x" })).await;
    for (field, value, says) in [
        ("start", "tomorrow", "isn't a date"),
        ("time", "25:00", "isn't a time"),
        ("repeat", "sometimes", "isn't a repeat"),
        ("priority", "urgent", "isn't a priority"),
        ("titel", "z", "unknown field"),
    ] {
        let mut change = json!({ "id": id(&task), "title": "y" });
        change[field] = value.into();
        let text = s.refused("update_task", change).await;
        assert!(text.contains(says), "{text}");
    }
    assert_eq!(s.call("get_task", json!({ "id": id(&task) })).await["title"], "x");
    s.refused("add_task", json!({ "title": "a", "subtasks": [" "] }))
        .await;
    s.refused("add_task", json!({ "title": "a", "list": "nope" }))
        .await;
    let inbox = s.call("list_tasks", json!({ "list": "inbox" })).await;
    assert_eq!(inbox["tasks"].as_array().unwrap().len(), 1, "nothing half added");
    assert!(
        s.refused("get_task", json!({ "id": "7@7" }))
            .await
            .contains("Look it up")
    );
}

// ---- notes ---------------------------------------------------------------------------------------

#[tokio::test]
async fn notes_are_edited_in_place() {
    let s = Setup::new().await;
    let folder = s.phone.create_folder(None, "Trips").unwrap();
    s.sync().await;
    let note = s
        .call(
            "create_note",
            json!({ "body": "Lisbon\nhotel: ?\nfood: ?", "folder_id": folder }),
        )
        .await;
    assert_eq!(
        (&note["title"], &note["folder_id"]),
        (&json!("Lisbon"), &json!(folder))
    );
    s.sync().await;

    // Written on the phone after the agent read it: kept.
    s.phone
        .set_note_body(id(&note), "Lisbon\nhotel: ?\nfood: ?\nsee: tram 28")
        .unwrap();
    s.sync().await;
    let edited = s
        .call(
            "edit_note",
            json!({
                "id": id(&note), "old_text": "hotel: ?", "new_text": "hotel: Alfama",
                "append": "- [ ] pack", "pinned": true, "folder_id": null,
            }),
        )
        .await;
    assert_eq!(edited["pinned"], true);
    s.sync().await;
    assert_eq!(
        s.phone.note_body(id(&note)).unwrap(),
        "Lisbon\nhotel: Alfama\nfood: ?\nsee: tram 28\n- [ ] pack"
    );
    assert_eq!(s.phone.notes(None).unwrap()[0].folder_id, None);

    let edit = |old: &str, new: &str| json!({ "id": id(&note), "old_text": old, "new_text": new });
    assert!(
        s.refused("edit_note", edit("hotel: ?", "x"))
            .await
            .contains("isn't in the note")
    );
    assert!(s.refused("edit_note", edit("a", "x")).await.contains("times"));
    let all = s.phone.note_body(id(&note)).unwrap();
    assert!(s.refused("edit_note", edit(&all, "")).await.contains("empty"));

    let listed = s.call("list_notes", json!({})).await;
    assert_eq!(listed["folders"][0]["title"], "Trips");
    assert_eq!(id(&listed["notes"][0]), id(&note));
    let text = s.refused("delete", json!({ "kind": "note", "id": folder })).await;
    assert!(text.contains("Nothing here"), "a folder isn't a note: {text}");
}

// ---- workouts ------------------------------------------------------------------------------------

#[tokio::test]
async fn workouts_are_planned_and_logged() {
    let s = Setup::new().await;
    let first = s
        .call(
            "create_workout",
            json!({
                "date": "2026-11-01", "title": "Push",
                "exercises": [{ "name": "Bench press", "sets": "60kg x 10 x 3\nshoulder hurt" }],
            }),
        )
        .await;
    assert_eq!(first["kept_as_plain_text"], json!(["shoulder hurt"]));

    let next = s
        .call(
            "create_workout",
            json!({ "repeat_from": id(&first), "today": TODAY }),
        )
        .await;
    assert_eq!((&next["date"], &next["title"]), (&json!(TODAY), &json!("Push")));
    let bench = &next["exercises"][0];
    assert_eq!(bench["last_time"]["date"], "2026-11-01");
    s.call(
        "log_sets",
        json!({ "exercise_id": id(bench), "sets": "62.5kg x 8 x 2" }),
    )
    .await;
    s.call(
        "add_exercise",
        json!({ "workout_id": id(&next), "name": "Dips", "sets": "bw x 12" }),
    )
    .await;

    s.sync().await;
    let workout = s.phone.workout(id(&next)).unwrap();
    assert_eq!(workout.exercises.len(), 2);
    let lines = &workout.exercises[0].lines;
    assert!(lines.len() == 2 && lines.iter().all(|l| l.done && l.weight == Some(62.5)));

    let history = s.call("exercise_history", json!({ "name": "bench PRESS" })).await;
    assert_eq!(history["sessions"][0]["top_weight"], 62.5);
    assert_eq!(history["sessions"][1]["volume"], 1800.0);
    assert!(
        s.refused("exercise_history", json!({ "name": "Squat" }))
            .await
            .contains("Bench press")
    );

    let updated = s
        .call(
            "update_exercise",
            json!({ "id": id(bench), "sets": "65kg x 5", "done": true }),
        )
        .await;
    assert_eq!(
        (&updated["exercises"][0]["sets"], &updated["exercises"][0]["done"]),
        (&json!("65kg x 5"), &json!(true))
    );
    assert!(updated["replaced_sets"].as_str().unwrap().contains("62.5kg"));
    s.call("update_workout", json!({ "id": id(&next), "title": "Push B" }))
        .await;
    let listed = s.call("list_workouts", json!({ "from": "2026-11-02" })).await;
    assert_eq!(listed["workouts"].as_array().unwrap().len(), 1);
    assert_eq!(listed["workouts"][0]["title"], "Push B");
}

// ---- everything ----------------------------------------------------------------------------------

#[tokio::test]
async fn everything_is_found_deleted_and_restored() {
    let s = Setup::new().await;
    let task = s.call("add_task", json!({ "title": "Book Lisbon flight" })).await;
    let note = s.call("create_note", json!({ "body": "Lisbon" })).await;
    let workout = s
        .call(
            "create_workout",
            json!({ "title": "Lisbon run", "exercises": [{ "name": "Run", "sets": "5km 28min" }] }),
        )
        .await;
    let run = &workout["exercises"][0];
    let count = |found: &Value| ["tasks", "notes", "workouts"].map(|k| found[k].as_array().unwrap().len());
    assert_eq!(
        count(&s.call("search", json!({ "query": "lisbon" })).await),
        [1, 1, 1]
    );

    for (kind, id) in [
        ("exercise", id(run)),
        ("task", id(&task)),
        ("note", id(&note)),
        ("workout", id(&workout)),
    ] {
        s.call("delete", json!({ "kind": kind, "id": id })).await;
    }
    assert_eq!(
        count(&s.call("search", json!({ "query": "lisbon" })).await),
        [0, 0, 0]
    );
    s.sync().await;
    assert!(s.phone.task_by_id(id(&task)).is_err());
    assert!(
        !s.phone.trash().unwrap().is_empty(),
        "in the trash, where the apps can restore it too"
    );

    for id in [id(&task), id(&note), id(&workout), id(run)] {
        s.call("restore", json!({ "id": id })).await;
    }
    assert_eq!(
        count(&s.call("search", json!({ "query": "lisbon" })).await),
        [1, 1, 1]
    );
    s.sync().await;
    assert_eq!(s.phone.workout(id(&workout)).unwrap().exercises.len(), 1);
}
