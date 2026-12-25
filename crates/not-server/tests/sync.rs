use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use futures_util::StreamExt;
use not_core::{Credentials, Error, INBOX, LiveSync, Store, SyncClient, SyncStatus};

fn day() -> not_core::date::Date {
    not_core::date::Date::parse("2026-11-16").unwrap()
}
use not_protocol::Poke;
use not_server::AppState;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio_tungstenite::tungstenite::client::IntoClientRequest;

fn today() -> not_core::date::Date {
    not_core::date::Date::parse("2026-11-08").unwrap()
}

struct Server {
    base: String,
    state: AppState,
}

impl Server {
    async fn start() -> Self {
        Self::serve(AppState::in_memory().unwrap()).await
    }

    async fn serve(state: AppState) -> Self {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let router = not_server::router(state.clone());
        tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        Self {
            base: format!("http://{addr}"),
            state,
        }
    }

    /// Pairs like a new device would, with a code from `not-server pair`.
    async fn pair(&self, name: &str) -> Credentials {
        let code = self.state.create_pairing_code().unwrap();
        SyncClient::pair(&self.base, &code.code, name).await.unwrap()
    }

    async fn client(&self, name: &str) -> SyncClient {
        SyncClient::from_credentials(&self.pair(name).await)
    }
}

#[tokio::test]
async fn two_devices_converge_through_server() {
    let server = Server::start().await;
    let mac_client = server.client("Mac").await;
    let phone_client = server.client("Phone").await;
    let mac = Store::open_in_memory().unwrap();
    let phone = Store::open_in_memory().unwrap();

    let milk = mac.add_task(INBOX, "milk", day()).unwrap();
    let report = mac_client.sync(&mac).await.unwrap();
    assert!(report.pushed);
    assert_eq!(report.pulled, 0, "own updates are not echoed back");

    phone_client.sync(&phone).await.unwrap();
    assert_eq!(phone.all_tasks().unwrap(), mac.all_tasks().unwrap());

    mac.rename(&milk, "oat milk").unwrap();
    phone.set_completed(&milk, true, today()).unwrap();
    mac_client.sync(&mac).await.unwrap();
    phone_client.sync(&phone).await.unwrap();
    mac_client.sync(&mac).await.unwrap();

    let tasks = mac.all_tasks().unwrap();
    assert_eq!(tasks, phone.all_tasks().unwrap());
    assert_eq!(tasks[0].title, "oat milk");
    assert!(tasks[0].completed_at.is_some());

    // Nothing left to exchange.
    let idle = phone_client.sync(&phone).await.unwrap();
    assert!(!idle.pushed);
    assert_eq!(idle.pulled, 0);
}

#[tokio::test]
async fn pairing_codes_are_single_use() {
    let server = Server::start().await;
    let code = server.state.create_pairing_code().unwrap();
    assert_eq!(code.code.len(), 11, "XXXXX-XXXXX");

    let mac = SyncClient::pair(&server.base, &code.code.to_lowercase(), "  Mac  ")
        .await
        .unwrap();
    assert_eq!(mac.device_name, "Mac");
    assert_eq!(mac.server_url, server.base);

    let reused = SyncClient::pair(&server.base, &code.code, "Phone")
        .await
        .unwrap_err();
    assert!(matches!(reused, Error::Invalid(_)), "{reused}");
    let wrong = SyncClient::pair(&server.base, "00000-00000", "Phone")
        .await
        .unwrap_err();
    assert!(matches!(wrong, Error::Invalid(_)), "{wrong}");
    let bad_url = SyncClient::pair("example.com", &code.code, "Phone")
        .await
        .unwrap_err();
    assert!(matches!(bad_url, Error::Invalid(_)), "{bad_url}");

    // A paired device can hand out codes too.
    let code = SyncClient::from_credentials(&mac)
        .create_pairing_code()
        .await
        .unwrap();
    let phone = SyncClient::pair(&server.base, &code.code, "Phone").await.unwrap();
    assert_ne!(phone.device_id, mac.device_id);
    assert_ne!(phone.token, mac.token);
}

#[tokio::test]
async fn rejects_unknown_token() {
    let server = Server::start().await;
    let store = Store::open_in_memory().unwrap();
    store.add_task(INBOX, "x", day()).unwrap();
    let err = SyncClient::new(&server.base, "nope")
        .sync(&store)
        .await
        .unwrap_err();
    assert!(matches!(err, Error::Unauthorized), "{err}");
}

#[tokio::test]
async fn revoked_devices_lose_access() {
    let server = Server::start().await;
    let mac = server.pair("Mac").await;
    let phone = server.client("Phone").await;

    let names: Vec<String> = phone
        .devices()
        .await
        .unwrap()
        .into_iter()
        .map(|d| d.name)
        .collect();
    assert_eq!(names, ["Mac", "Phone"]);

    phone.revoke(mac.device_id).await.unwrap();
    let store = Store::open_in_memory().unwrap();
    store.add_task(INBOX, "x", day()).unwrap();
    let err = SyncClient::from_credentials(&mac).sync(&store).await.unwrap_err();
    assert!(matches!(err, Error::Unauthorized), "{err}");
    assert_eq!(phone.devices().await.unwrap().len(), 1);
    assert!(matches!(
        phone.revoke(mac.device_id).await,
        Err(Error::NotFound(_))
    ));
}

#[tokio::test]
async fn a_paired_device_lets_an_agent_in() {
    let server = Server::start().await;
    let phone = server.client("Phone").await;
    let agent = phone.add_agent("  Claude Code ").await.unwrap();
    assert_eq!(agent.device.name, "Claude Code");
    assert!(
        phone
            .devices()
            .await
            .unwrap()
            .iter()
            .any(|d| d.id == agent.device.id)
    );

    phone.revoke(agent.device.id).await.unwrap();
    assert_eq!(phone.devices().await.unwrap().len(), 1);
    // Nobody without a token of their own makes one.
    let stranger = SyncClient::new(&server.base, "nope");
    assert!(matches!(stranger.add_agent("x").await, Err(Error::Unauthorized)));
}

/// The status of a request made with `token`, driven through the router in-process.
async fn status(state: &AppState, token: &str, method: &str, path: &str, body: &str) -> u16 {
    use tower::ServiceExt;
    let request = axum::http::Request::builder()
        .method(method)
        .uri(path)
        .header("authorization", format!("Bearer {token}"))
        .header("content-type", "application/json")
        .body(axum::body::Body::from(body.to_owned()))
        .unwrap();
    let response = not_server::router(state.clone()).oneshot(request).await.unwrap();
    response.status().as_u16()
}

const PING: &str = r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#;

/// 403 rather than 401, which would tell an app that its device was revoked.
#[tokio::test]
async fn an_agents_token_only_opens_mcp() {
    let server = Server::start().await;
    let phone = server.client("Phone").await;
    let agent = phone.add_agent("Agent").await.unwrap();
    let share = phone.create_share(INBOX, false).await.unwrap();
    let blob = format!("/v1/blobs/{}.png", "0".repeat(64));
    let phone_id = phone.devices().await.unwrap()[0].id;

    for (method, path, body) in [
        ("POST", "/v1/push", r#"{"updates":[]}"#),
        ("GET", "/v1/pull?since=0", ""),
        ("GET", "/v1/ws", ""),
        ("POST", "/v1/pairings", ""),
        ("POST", "/v1/agents", r#"{"name":"Spare"}"#),
        ("GET", "/v1/devices", ""),
        ("DELETE", &format!("/v1/devices/{phone_id}"), ""),
        ("GET", "/v1/shares", ""),
        ("POST", "/v1/shares", r#"{"list_id":"inbox","can_edit":true}"#),
        ("DELETE", &format!("/v1/shares/{}", share.id), ""),
        ("GET", &blob, ""),
        ("PUT", &blob, "x"),
    ] {
        let refused = status(&server.state, &agent.token, method, path, body).await;
        assert_eq!(refused, 403, "{method} {path}");
    }
    let mut request = format!("{}/v1/ws", server.base.replace("http", "ws"))
        .into_client_request()
        .unwrap();
    request.headers_mut().insert(
        "authorization",
        format!("Bearer {}", agent.token).parse().unwrap(),
    );
    let Err(tokio_tungstenite::tungstenite::Error::Http(refused)) =
        tokio_tungstenite::connect_async(request).await
    else {
        panic!("an agent opened the WebSocket")
    };
    assert_eq!(refused.status(), 403);

    // Nothing came of any of it.
    let names: Vec<String> = phone
        .devices()
        .await
        .unwrap()
        .into_iter()
        .map(|d| d.name)
        .collect();
    assert_eq!(names, ["Phone", "Agent"]);
    assert_eq!(phone.shares().await.unwrap(), [share]);

    assert_eq!(
        status(&server.state, &agent.token, "POST", "/mcp", PING).await,
        200
    );
}

#[tokio::test]
async fn revoking_an_agent_ends_its_access() {
    let server = Server::start().await;
    let phone = server.client("Phone").await;
    let agent = phone.add_agent("Agent").await.unwrap();
    let spare = SyncClient::new(&server.base, &agent.token)
        .add_agent("Spare")
        .await;
    assert!(matches!(spare, Err(Error::Status(403))), "{spare:?}");

    phone.revoke(agent.device.id).await.unwrap();
    assert_eq!(
        status(&server.state, &agent.token, "POST", "/mcp", PING).await,
        401
    );
    assert_eq!(
        status(&server.state, &agent.token, "GET", "/v1/devices", "").await,
        401
    );
}

#[tokio::test]
async fn devices_say_which_are_agents() {
    use tower::ServiceExt;
    let server = Server::start().await;
    let phone = server.pair("Phone").await;
    let agent = SyncClient::from_credentials(&phone)
        .add_agent("Agent")
        .await
        .unwrap();
    // Pairing by code makes a device, whoever sends the code.
    let code = server.state.create_pairing_code().unwrap().code;
    let request = format!(r#"{{"code":"{code}","name":"Mac"}}"#);
    let paired = status(&server.state, &agent.token, "POST", "/v1/pair", &request).await;
    assert_eq!(paired, 200);

    let request = axum::http::Request::get("/v1/devices")
        .header("authorization", format!("Bearer {}", phone.token))
        .body(axum::body::Body::empty())
        .unwrap();
    let response = not_server::router(server.state.clone())
        .oneshot(request)
        .await
        .unwrap();
    let body = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
    let devices: Vec<serde_json::Value> = serde_json::from_slice(&body).unwrap();
    let agents: Vec<_> = devices
        .iter()
        .map(|d| (d["name"].as_str().unwrap(), d.get("agent")))
        .collect();
    let yes = serde_json::Value::Bool(true);
    assert_eq!(agents, [("Phone", None), ("Agent", Some(&yes)), ("Mac", None)]);
}

#[tokio::test]
async fn a_server_from_before_agents_says_to_update_it() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, axum::Router::new()).await.unwrap() });
    let error = SyncClient::new(&base, "t").add_agent("x").await.unwrap_err();
    assert!(error.to_string().contains("too old"), "{error}");
}

#[tokio::test]
async fn websocket_pokes_on_push() {
    let server = Server::start().await;
    let credentials = server.pair("Mac").await;
    let mut request = format!("{}/v1/ws", server.base.replace("http", "ws"))
        .into_client_request()
        .unwrap();
    request.headers_mut().insert(
        "authorization",
        format!("Bearer {}", credentials.token).parse().unwrap(),
    );
    let (mut socket, _) = tokio_tungstenite::connect_async(request).await.unwrap();

    let next_poke = async |socket: &mut tokio_tungstenite::WebSocketStream<_>| -> Poke {
        let msg = tokio::time::timeout(Duration::from_secs(2), socket.next())
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        serde_json::from_str(msg.to_text().unwrap()).unwrap()
    };
    assert_eq!(next_poke(&mut socket).await, Poke { seq: 0 }, "head on connect");

    let store = Store::open_in_memory().unwrap();
    store.add_task(INBOX, "x", day()).unwrap();
    server.client("Phone").await.sync(&store).await.unwrap();
    assert_eq!(next_poke(&mut socket).await, Poke { seq: 1 });
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_sync_propagates_both_ways() {
    let server = Server::start().await;
    let runtime = tokio::runtime::Handle::current();
    let mac = Arc::new(Store::open_in_memory().unwrap());
    let phone = Arc::new(Store::open_in_memory().unwrap());
    let _mac_sync = LiveSync::start(&runtime, mac.clone(), server.client("Mac").await, |_| {});
    let _phone_sync = LiveSync::start(&runtime, phone.clone(), server.client("Phone").await, |_| {});

    mac.add_task(INBOX, "milk", day()).unwrap();
    wait_until(|| phone.all_tasks().unwrap().len() == 1).await;

    let milk = phone.all_tasks().unwrap()[0].id.clone();
    phone.set_completed(&milk, true, today()).unwrap();
    wait_until(|| mac.all_tasks().unwrap()[0].completed_at.is_some()).await;
}

/// A way to `base` on which WebSockets can go silent without closing, as when a phone changes networks.
/// Returns its address, how many sockets were opened, and what silences those open by then.
async fn flaky_way_to(base: &str) -> (String, Arc<AtomicUsize>, Arc<AtomicUsize>) {
    let to = base.trim_start_matches("http://").to_owned();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let (opened, silenced) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
    let counts = (opened.clone(), silenced.clone());
    tokio::spawn(async move {
        while let Ok((mut near, _)) = listener.accept().await {
            let (to, opened, silenced) = (to.clone(), counts.0.clone(), counts.1.clone());
            tokio::spawn(async move {
                let mut far = tokio::net::TcpStream::connect(to).await.unwrap();
                let (mut up, mut down) = ([0; 4096], [0; 4096]);
                let mut socket = None;
                loop {
                    tokio::select! {
                        n = near.read(&mut up) => {
                            let Ok(n @ 1..) = n else { return };
                            if up[..n].starts_with(b"GET /v1/ws") {
                                socket = Some(opened.fetch_add(1, Ordering::SeqCst));
                            }
                            if socket.is_none_or(|s| s >= silenced.load(Ordering::SeqCst)) {
                                far.write_all(&up[..n]).await.unwrap();
                            }
                        }
                        n = far.read(&mut down) => {
                            let Ok(n @ 1..) = n else { return };
                            if socket.is_none_or(|s| s >= silenced.load(Ordering::SeqCst)) {
                                near.write_all(&down[..n]).await.unwrap();
                            }
                        }
                    }
                }
            });
        }
    });
    (address, opened, silenced)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_sync_notices_a_socket_that_went_silent() {
    let server = Server::start().await;
    let (address, opened, silenced) = flaky_way_to(&server.base).await;
    let credentials = Credentials {
        server_url: address,
        ..server.pair("Phone").await
    };
    let phone = Arc::new(Store::open_in_memory().unwrap());
    let client = SyncClient::from_credentials(&credentials);
    let _live = LiveSync::start(&tokio::runtime::Handle::current(), phone.clone(), client, |_| {});
    let (mac, mac_client) = (Store::open_in_memory().unwrap(), server.client("Mac").await);
    mac.add_task(INBOX, "before", day()).unwrap();
    mac_client.sync(&mac).await.unwrap();
    wait_until(|| phone.all_tasks().unwrap().len() == 1).await;

    silenced.store(opened.load(Ordering::SeqCst), Ordering::SeqCst);
    phone.add_task(INBOX, "asks", day()).unwrap();
    let deadline = Instant::now() + Duration::from_secs(20);
    while mac.all_tasks().unwrap().len() < 2 {
        assert!(Instant::now() < deadline, "the phone's change was pushed");
        mac_client.sync(&mac).await.unwrap();
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    // The answer comes after the phone's round, so only a poke tells of it.
    tokio::time::sleep(Duration::from_millis(500)).await;
    mac.add_task(INBOX, "answer", day()).unwrap();
    mac_client.sync(&mac).await.unwrap();
    while phone.all_tasks().unwrap().len() < 3 {
        assert!(Instant::now() < deadline, "the phone never heard of the answer");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_sync_reports_revocation() {
    let server = Server::start().await;
    let runtime = tokio::runtime::Handle::current();
    let credentials = server.pair("Mac").await;
    let store = Arc::new(Store::open_in_memory().unwrap());
    let last = Arc::new(Mutex::new(None));
    let live = LiveSync::start(
        &runtime,
        store.clone(),
        SyncClient::from_credentials(&credentials),
        {
            let last = last.clone();
            move |status| *last.lock().unwrap() = Some(status)
        },
    );
    wait_until(|| {
        *last.lock().unwrap()
            == Some(SyncStatus::Synced {
                picture_problem: None,
            })
    })
    .await;

    assert!(server.state.revoke(credentials.device_id).unwrap());
    live.sync_now();
    wait_until(|| *last.lock().unwrap() == Some(SyncStatus::Unauthorized)).await;
}

async fn wait_until(condition: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !condition() {
        assert!(Instant::now() < deadline, "timed out waiting for sync");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn undo_works_while_live_sync_runs() {
    let server = Server::start().await;
    let runtime = tokio::runtime::Handle::current();
    let phone = Arc::new(Store::open_in_memory().unwrap());
    let mac = Arc::new(Store::open_in_memory().unwrap());
    let _phone_sync = LiveSync::start(&runtime, phone.clone(), server.client("Phone").await, |_| {});
    let _mac_sync = LiveSync::start(&runtime, mac.clone(), server.client("Mac").await, |_| {});

    let id = phone.add_task(INBOX, "probe", day()).unwrap();
    wait_until(|| mac.all_tasks().unwrap().len() == 1).await;
    phone.delete(&id).unwrap();
    wait_until(|| mac.all_tasks().unwrap().is_empty()).await;

    assert!(phone.undo().unwrap());
    assert_eq!(phone.all_tasks().unwrap().len(), 1, "restored on the phone");
    wait_until(|| mac.all_tasks().unwrap().len() == 1).await;
}

#[tokio::test]
async fn note_images_travel_beside_the_doc() {
    let server = Server::start().await;
    let mac_client = server.client("Mac").await;
    let phone_client = server.client("Phone").await;
    let mac = Store::open_in_memory().unwrap();
    let phone = Store::open_in_memory().unwrap();

    let png = b"\x89PNG\r\n\x1a\nnot really pixels";
    let id = mac.add_image(png).unwrap();
    assert_eq!(mac.add_image(png).unwrap(), id, "same picture, one blob");
    let note = mac
        .create_note(
            None,
            &format!("Trip\n{}\nview", not_core::markdown::image_markup(&id)),
        )
        .unwrap();
    let report = mac_client.sync(&mac).await.unwrap();
    assert_eq!((report.images_up, report.image_error), (1, None));
    assert_eq!(mac_client.sync(&mac).await.unwrap().images_up, 0, "uploaded once");

    assert_eq!(phone.image(&id).unwrap(), None);
    let report = phone_client.sync(&phone).await.unwrap();
    assert_eq!(report.images_down, 1);
    assert_eq!(phone.image(&id).unwrap().as_deref(), Some(&png[..]));
    assert!(phone.note_body(&note).unwrap().contains(&id));

    // The server checks an upload is what its name says.
    let wrong = format!("{}.png", "0".repeat(64));
    use tower::ServiceExt;
    let request = axum::http::Request::put(format!("/v1/blobs/{wrong}"))
        .header(
            "authorization",
            format!("Bearer {}", server.pair("Curl").await.token),
        )
        .body(axum::body::Body::from(png.to_vec()))
        .unwrap();
    let response = not_server::router(server.state.clone())
        .oneshot(request)
        .await
        .unwrap();
    assert_eq!(response.status(), 422);
}

/// The server behind a proxy that answers 413 to these images, counting the tries.
async fn behind_a_strict_proxy(server: &Server, refused: &[&str]) -> (String, Arc<Mutex<Vec<String>>>) {
    let tries = Arc::new(Mutex::new(Vec::new()));
    let refused: Vec<String> = refused.iter().map(|id| format!("/v1/blobs/{id}")).collect();
    let router = not_server::router(server.state.clone()).layer(axum::middleware::from_fn({
        let tries = tries.clone();
        move |request: axum::extract::Request, next: axum::middleware::Next| {
            let path = request.uri().path().to_owned();
            let refuse = request.method() == axum::http::Method::PUT && refused.contains(&path);
            if refuse {
                tries.lock().unwrap().push(path);
            }
            async move {
                if refuse {
                    axum::response::IntoResponse::into_response(axum::http::StatusCode::PAYLOAD_TOO_LARGE)
                } else {
                    next.run(request).await
                }
            }
        }
    }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    (base, tries)
}

fn png(n: u8) -> Vec<u8> {
    [b"\x89PNG\r\n\x1a\n picture ".as_slice(), &[n]].concat()
}

#[tokio::test]
async fn a_refused_image_holds_up_no_other() {
    let server = Server::start().await;
    let mac_client = server.client("Mac").await;
    let mac = Store::open_in_memory().unwrap();
    let phone = Store::open_in_memory().unwrap();
    let mut ids: Vec<String> = (0..3).map(|n| phone.add_image(&png(n)).unwrap()).collect();
    ids.sort(); // The order they're sent in: the first is refused.
    let (base, tries) = behind_a_strict_proxy(&server, &[&ids[0]]).await;
    let phone_client = SyncClient::new(&base, &server.pair("Phone").await.token);

    let on_mac = mac.add_image(&png(9)).unwrap();
    mac.create_note(None, &not_core::markdown::image_markup(&on_mac))
        .unwrap();
    mac_client.sync(&mac).await.unwrap();

    let report = phone_client.sync(&phone).await.unwrap();
    assert_eq!((report.images_up, report.images_down), (2, 1));
    assert_eq!(report.images_unsent, 1);
    assert_eq!(report.image_error.as_deref(), Some("server responded 413"));
    assert!(phone.image(&on_mac).unwrap().is_some());

    // It waits before it's sent again, and is still known to be missing on the server.
    let report = phone_client.sync(&phone).await.unwrap();
    assert_eq!(
        (report.images_up, report.images_unsent, report.image_error),
        (0, 1, None)
    );
    assert_eq!(tries.lock().unwrap().len(), 1);

    // Past the proxy, it goes.
    let direct = server.client("Phone at home").await;
    let report = direct.sync(&phone).await.unwrap();
    assert_eq!((report.images_up, report.images_unsent), (1, 0));
}

#[tokio::test]
async fn live_sync_says_which_images_were_not_sent() {
    let server = Server::start().await;
    let phone = Arc::new(Store::open_in_memory().unwrap());
    let ids = [
        phone.add_image(&png(1)).unwrap(),
        phone.add_image(&png(2)).unwrap(),
    ];
    let (base, _) = behind_a_strict_proxy(&server, &[&ids[0], &ids[1]]).await;
    let client = SyncClient::new(&base, &server.pair("Phone").await.token);
    let last = Arc::new(Mutex::new(None));
    let _live = LiveSync::start(&tokio::runtime::Handle::current(), phone, client, {
        let last = last.clone();
        move |status| *last.lock().unwrap() = Some(status)
    });
    wait_until(|| {
        let last = last.lock().unwrap();
        let Some(SyncStatus::Synced {
            picture_problem: Some(problem),
        }) = &*last
        else {
            return false;
        };
        problem.starts_with("2 pictures couldn't be sent (server responded 413).")
    })
    .await;
}

#[tokio::test]
async fn images_of_notes_in_the_trash_are_downloaded() {
    let server = Server::start().await;
    let mac_client = server.client("Mac").await;
    let mac = Store::open_in_memory().unwrap();
    let add = |bytes: &[u8]| {
        let image = mac.add_image(bytes).unwrap();
        let body = not_core::markdown::image_markup(&image);
        (mac.create_note(None, &body).unwrap(), image)
    };
    let (trashed, kept) = add(b"\x89PNG\r\n\x1a\nin the trash");
    let (purged, gone) = add(b"\x89PNG\r\n\x1a\ndeleted for good");
    mac.delete_note_or_folder(&trashed).unwrap();
    mac.delete_note_or_folder(&purged).unwrap();
    mac.delete_forever(&purged).unwrap();
    mac_client.sync(&mac).await.unwrap();

    let phone = Store::open_in_memory().unwrap();
    let report = server.client("Phone").await.sync(&phone).await.unwrap();
    assert_eq!((report.images_down, report.image_error), (1, None));
    assert!(phone.image(&kept).unwrap().is_some());
    assert_eq!(phone.image(&gone).unwrap(), None);
    assert_eq!(phone.backup_images_missing().unwrap(), 0);
}

#[tokio::test]
async fn images_from_a_backup_go_to_a_new_server() {
    let (old, new) = (Server::start().await, Server::start().await);
    let mac_client = old.client("Mac").await;
    let mac = Store::open_in_memory().unwrap();
    let png = b"\x89PNG\r\n\x1a\nin a backup";
    let id = mac.add_image(png).unwrap();
    mac.create_note(None, &format!("Trip\n{}", not_core::markdown::image_markup(&id)))
        .unwrap();
    assert_eq!(mac_client.sync(&mac).await.unwrap().images_up, 1);
    let backup = mac.backup().unwrap();
    // An image that is already here keeps what is known of it: the server has it.
    mac.restore_backup(&backup).unwrap();
    assert_eq!(mac_client.sync(&mac).await.unwrap().images_up, 0);
    assert_eq!(mac.image(&id).unwrap().as_deref(), Some(&png[..]));

    let restored = Store::open_in_memory().unwrap();
    restored.restore_backup(&backup).unwrap();
    let report = new.client("Mac").await.sync(&restored).await.unwrap();
    assert_eq!((report.images_up, report.image_error), (1, None));
    let phone = Store::open_in_memory().unwrap();
    let report = new.client("Phone").await.sync(&phone).await.unwrap();
    assert_eq!(report.images_down, 1);
    assert_eq!(phone.image(&id).unwrap().as_deref(), Some(&png[..]));
}

#[tokio::test]
async fn compacting_the_log_keeps_every_device_whole() {
    let server = Server::start().await;
    let phone_client = server.client("Phone").await;
    let mac_client = server.client("Mac").await;
    let phone = Store::open_in_memory().unwrap();
    let mac = Store::open_in_memory().unwrap();

    // Many small pushes; the Mac syncs halfway through, then sleeps.
    for i in 0..30 {
        phone.add_task(INBOX, &format!("task {i}"), day()).unwrap();
        phone_client.sync(&phone).await.unwrap();
        if i == 14 {
            mac_client.sync(&mac).await.unwrap();
        }
    }
    let before = server.state.compact().unwrap().expect("something to compact");
    assert_eq!(before.rows, 30);
    assert!(server.state.compact().unwrap().is_none(), "already one row");

    // A device behind the snapshot, one that never synced, and the one that pushed it all.
    mac_client.sync(&mac).await.unwrap();
    let laptop = Store::open_in_memory().unwrap();
    server.client("Laptop").await.sync(&laptop).await.unwrap();
    phone_client.sync(&phone).await.unwrap();
    for s in [&phone, &mac, &laptop] {
        assert_eq!(s.all_tasks().unwrap().len(), 30);
    }

    // Life goes on: edits after the snapshot flow as before, both ways.
    mac.add_task(INBOX, "after", day()).unwrap();
    mac_client.sync(&mac).await.unwrap();
    phone_client.sync(&phone).await.unwrap();
    assert_eq!(phone.all_tasks().unwrap().len(), 31);
    assert_eq!(before.seq, 30, "the snapshot kept the last row's seq");
}

// ---- a server put back from an older copy (ADR 0035) ----

/// A server on files, whose files can be copied and put back.
struct Restorable {
    dir: PathBuf,
    /// Names the next copy or restored folder.
    n: usize,
    live: PathBuf,
    server: Server,
}

impl Restorable {
    async fn start(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("not-restore-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let live = dir.join("live");
        std::fs::create_dir_all(&live).unwrap();
        let server = Server::serve(AppState::open(live.join("not.db")).unwrap()).await;
        Self {
            dir,
            n: 0,
            live,
            server,
        }
    }

    /// Copies files into a new folder: from each source, the web replica's or the log's.
    fn copy(&mut self, sources: &[(&Path, bool)]) -> PathBuf {
        self.n += 1;
        let to = self.dir.join(self.n.to_string());
        std::fs::create_dir_all(&to).unwrap();
        for (from, replica) in sources {
            for file in std::fs::read_dir(from).unwrap() {
                let file = file.unwrap();
                if file.file_name().to_string_lossy().contains("replica") == *replica {
                    std::fs::copy(file.path(), to.join(file.file_name())).unwrap();
                }
            }
        }
        to
    }

    fn backup(&mut self) -> PathBuf {
        let live = self.live.clone();
        self.copy(&[(&live, false), (&live, true)])
    }

    /// Starts again, at another address, on a copy of these files.
    async fn run_on(&mut self, log: &Path, replica: &Path) {
        self.live = self.copy(&[(log, false), (replica, true)]);
        self.server = Server::serve(AppState::open(self.live.join("not.db")).unwrap()).await;
    }

    async fn restore(&mut self, backup: &Path) {
        self.run_on(backup, backup).await;
    }

    /// A device paired before, at the server's current address.
    fn client(&self, device: &Credentials) -> SyncClient {
        SyncClient::new(&self.server.base, &device.token)
    }

    async fn sync(&self, device: &Credentials, store: &Store) -> not_core::SyncReport {
        self.client(device).sync(store).await.unwrap()
    }

    /// What a device paired just now gets.
    async fn fresh(&self) -> Vec<String> {
        let store = Store::open_in_memory().unwrap();
        self.server.client("Fresh").await.sync(&store).await.unwrap();
        titles(&store)
    }
}

impl Drop for Restorable {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn titles(store: &Store) -> Vec<String> {
    let mut titles: Vec<_> = store.all_tasks().unwrap().into_iter().map(|t| t.title).collect();
    titles.sort();
    titles
}

fn add(store: &Store, title: &str) {
    store.add_task(INBOX, title, day()).unwrap();
}

fn memory() -> Store {
    Store::open_in_memory().unwrap()
}

#[tokio::test]
async fn devices_notice_a_server_restored_from_an_older_backup() {
    let mut s = Restorable::start("older").await;
    let (a, b) = (memory(), memory());
    let (ca, cb) = (s.server.pair("A").await, s.server.pair("B").await);
    add(&a, "one");
    s.sync(&ca, &a).await;
    s.sync(&cb, &b).await;
    let backup = s.backup();
    for title in ["two", "three", "four"] {
        add(&a, title);
        s.sync(&ca, &a).await;
        s.sync(&cb, &b).await;
    }

    s.restore(&backup).await;
    add(&a, "after");
    assert!(s.sync(&ca, &a).await.pushed);
    s.sync(&cb, &b).await;
    let all = ["after", "four", "one", "three", "two"];
    assert_eq!(titles(&b), all);
    assert_eq!(s.fresh().await, all);

    // Once is enough: no more resets, with the server started again or not.
    s.sync(&ca, &a).await;
    for restart in [false, true] {
        if restart {
            let live = s.live.clone();
            s.restore(&live).await;
        }
        for (device, store) in [(&ca, &a), (&cb, &b)] {
            let report = s.sync(device, store).await;
            assert_eq!((report.pushed, report.pulled), (false, 0));
        }
    }
    // The backup's row and one full push per device: nothing was appended before starting over.
    assert_eq!(s.server.state.compact().unwrap().unwrap().rows, 3);
}

/// A device that never saw what was lost takes the log past everyone's cursor before they're back.
#[tokio::test]
async fn devices_notice_even_after_the_log_has_grown_past_them() {
    let mut s = Restorable::start("grown").await;
    let (a, b, c) = (memory(), memory(), memory());
    let (ca, cb, cc) = (
        s.server.pair("A").await,
        s.server.pair("B").await,
        s.server.pair("C").await,
    );
    add(&a, "one");
    s.sync(&ca, &a).await;
    s.sync(&cc, &c).await;
    let backup = s.backup();
    add(&a, "lost");
    s.sync(&ca, &a).await;
    s.sync(&cb, &b).await;

    s.restore(&backup).await;
    for i in 0..5 {
        add(&c, &format!("new {i}"));
        let report = s.sync(&cc, &c).await;
        assert_eq!(report.pulled, 0, "C saw nothing that was lost: no reset");
    }
    // Nothing of its own to push: it notices when it pulls.
    s.sync(&cb, &b).await;
    s.sync(&ca, &a).await;
    s.sync(&cc, &c).await;
    let all = ["lost", "new 0", "new 1", "new 2", "new 3", "new 4", "one"];
    for store in [&a, &b, &c] {
        assert_eq!(titles(store), all);
    }
    assert_eq!(s.fresh().await, all);
}

#[tokio::test]
async fn restarts_compaction_and_an_empty_log_are_not_a_loss() {
    let mut s = Restorable::start("same").await;
    let (a, b) = (memory(), memory());
    let (ca, cb) = (s.server.pair("A").await, s.server.pair("B").await);
    let quiet = |r: not_core::SyncReport| assert_eq!((r.pushed, r.pulled), (false, 0));
    quiet(s.sync(&ca, &a).await);
    let live = s.live.clone();
    s.restore(&live).await;
    quiet(s.sync(&ca, &a).await);

    for i in 0..4 {
        add(&a, &format!("task {i}"));
        s.sync(&ca, &a).await;
        if i == 1 {
            s.sync(&cb, &b).await;
        }
    }
    assert_eq!(s.server.state.compact().unwrap().unwrap().rows, 4);
    // A CLI command beside the running server.
    drop(AppState::open_for_command(s.live.join("not.db"), None).unwrap());
    quiet(s.sync(&ca, &a).await);
    let live = s.live.clone();
    s.restore(&live).await;
    quiet(s.sync(&ca, &a).await);
    // B is behind the snapshot: it only pulls that.
    let report = s.sync(&cb, &b).await;
    assert_eq!((report.pushed, report.pulled), (false, 1));
    assert_eq!(titles(&b).len(), 4);
}

#[tokio::test]
async fn a_web_replica_ahead_of_a_restored_log_puts_its_edits_back() {
    let mut s = Restorable::start("replica").await;
    let a = memory();
    let ca = s.server.pair("A").await;
    let browser = s.server.pair("Browser").await.token;
    add(&a, "one");
    s.sync(&ca, &a).await;
    let backup = s.backup();
    web(&s.server.state, &browser, Some("from the web")).await;

    // The log alone is put back; the phone never saw the web's task.
    let replica = s.live.clone();
    s.run_on(&backup, &replica).await;
    for i in 0..3 {
        add(&a, &format!("new {i}"));
        s.sync(&ca, &a).await;
    }
    let page = web(&s.server.state, &browser, None).await;
    assert!(page.contains("from the web") && page.contains("new 2"), "{page}");
    s.sync(&ca, &a).await;
    let all = ["from the web", "new 0", "new 1", "new 2", "one"];
    assert_eq!(titles(&a), all);
    assert_eq!(s.fresh().await, all);
}

/// Opens the inbox in a browser, or adds a task to it.
async fn web(state: &AppState, token: &str, add: Option<&str>) -> String {
    use http_body_util::BodyExt;
    use tower::ServiceExt;
    let request = match add {
        None => axum::http::Request::get("/l/inbox").body(axum::body::Body::empty()),
        Some(text) => axum::http::Request::post("/l/inbox/add")
            .header("content-type", "application/x-www-form-urlencoded")
            .body(format!("text={}", text.replace(' ', "+")).into()),
    };
    let mut request = request.unwrap();
    request
        .headers_mut()
        .insert("cookie", format!("not_session={token}").parse().unwrap());
    let response = not_server::router(state.clone()).oneshot(request).await.unwrap();
    let body = response.into_body().collect().await.unwrap().to_bytes();
    String::from_utf8_lossy(&body).into_owned()
}

#[tokio::test]
async fn images_a_restored_server_lost_are_sent_again() {
    let mut s = Restorable::start("images").await;
    let a = memory();
    let ca = s.server.pair("A").await;
    add(&a, "one");
    s.sync(&ca, &a).await;
    let backup = s.backup();
    let png = b"\x89PNG\r\n\x1a\nnot really pixels";
    let id = a.add_image(png).unwrap();
    a.create_note(None, &format!("Trip\n{}", not_core::markdown::image_markup(&id)))
        .unwrap();
    assert_eq!(s.sync(&ca, &a).await.images_up, 1);

    s.restore(&backup).await;
    assert_eq!(s.sync(&ca, &a).await.images_up, 1);
    assert_eq!(s.sync(&ca, &a).await.images_up, 0);
    let fresh = memory();
    let report = s.server.client("Fresh").await.sync(&fresh).await.unwrap();
    assert_eq!(report.images_down, 1);
    assert_eq!(fresh.image(&id).unwrap().as_deref(), Some(&png[..]));
}

/// An app from before positions: what it sends, and that nothing it reads has changed.
#[tokio::test]
async fn an_old_app_syncs_with_a_new_server() {
    use http_body_util::BodyExt;
    use tower::ServiceExt;
    let server = Server::start().await;
    let old = server.pair("Old app").await.token;
    let send = |method: &str, path: &str, body: String| {
        let request = axum::http::Request::builder()
            .method(method)
            .uri(path)
            .header("authorization", format!("Bearer {old}"))
            .header("content-type", "application/json")
            .body(axum::body::Body::from(body))
            .unwrap();
        let router = not_server::router(server.state.clone());
        async move {
            let response = router.oneshot(request).await.unwrap();
            assert_eq!(response.status(), 200);
            let bytes = response.into_body().collect().await.unwrap().to_bytes();
            serde_json::from_slice::<serde_json::Value>(&bytes).unwrap()
        }
    };
    let push = r#"{"updates":[{"doc":"workspace","data":"AAH+/w=="}]}"#;
    assert_eq!(send("POST", "/v1/push", push.into()).await["seq"], 1);
    // Even with a cursor past the head: it couldn't act on being told.
    let pulled = send("GET", "/v1/pull?since=9", String::new()).await;
    assert_eq!(
        (&pulled["seq"], &pulled["more"]),
        (&serde_json::json!(9), &serde_json::json!(false))
    );
    assert_eq!(pulled["updates"], serde_json::json!([]));
    assert_eq!(send("POST", "/v1/push", push.into()).await["seq"], 2);
}

/// A server from before positions, with answers written out as it gave them.
async fn old_server() -> String {
    use axum::extract::{Query, State};
    use axum::routing::{get, post};
    use serde_json::{Value, json};
    type Log = Arc<Mutex<Vec<Value>>>;
    async fn push(State(log): State<Log>, axum::Json(body): axum::Json<Value>) -> axum::Json<Value> {
        let mut log = log.lock().unwrap();
        log.extend(body["updates"].as_array().unwrap().iter().cloned());
        axum::Json(json!({"seq": log.len()}))
    }
    async fn pull(
        State(log): State<Log>,
        Query(query): Query<std::collections::HashMap<String, String>>,
    ) -> axum::Json<Value> {
        let log = log.lock().unwrap();
        let since: usize = query["since"].parse().unwrap();
        let updates: Vec<_> = log
            .iter()
            .enumerate()
            .skip(since)
            .map(|(i, u)| json!({"seq": i + 1, "doc": u["doc"], "data": u["data"]}))
            .collect();
        axum::Json(json!({"updates": updates, "seq": log.len().max(since), "more": false}))
    }
    let router = axum::Router::new()
        .route("/v1/push", post(push))
        .route("/v1/pull", get(pull))
        .with_state(Log::default());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    base
}

#[tokio::test]
async fn a_new_app_syncs_with_an_old_server() {
    let client = SyncClient::new(&old_server().await, "token");
    let (a, b) = (memory(), memory());
    add(&a, "one");
    client.sync(&a).await.unwrap();
    client.sync(&b).await.unwrap();
    add(&b, "two");
    client.sync(&b).await.unwrap();
    client.sync(&a).await.unwrap();
    for store in [&a, &b] {
        assert_eq!(titles(store), ["one", "two"]);
        let report = client.sync(store).await.unwrap();
        assert_eq!((report.pushed, report.pulled), (false, 0));
    }
}

/// The app was updated first, then the server, on files put back from an older copy.
#[tokio::test]
async fn a_cursor_from_an_old_server_past_the_head_starts_over() {
    let old = SyncClient::new(&old_server().await, "token");
    let a = memory();
    for title in ["one", "two", "three"] {
        add(&a, title);
        old.sync(&a).await.unwrap();
    }
    let server = Server::start().await;
    add(&a, "four");
    server.client("A").await.sync(&a).await.unwrap();
    let fresh = memory();
    server.client("Fresh").await.sync(&fresh).await.unwrap();
    assert_eq!(titles(&fresh), ["four", "one", "three", "two"]);
}
