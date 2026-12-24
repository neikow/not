use std::net::SocketAddr;
use std::process::ExitCode;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use not_protocol::PairingLink;
use not_server::{AppState, GithubConfig, PAIRING_CODE_TTL};
use qrcode::QrCode;
use qrcode::render::unicode::Dense1x2;
use tracing_subscriber::EnvFilter;

/// How long open requests and WebSockets get to finish once the server is told to stop. Docker
/// kills a container 10 seconds after asking.
const STOP_TIMEOUT: Duration = Duration::from_secs(5);

const USAGE: &str = "\
usage: not-server [command]

commands:
  serve         run the sync server (default)
  pair [URL]    print a one-time code to pair a device, plus a QR code when the
                server's public URL is known (argument or NOT_PUBLIC_URL)
  mcp [URL [NAME]]  let an AI agent in: prints a token and how to connect Claude Code to
                this server's MCP endpoint, <URL>/mcp (URL as for pair; NAME for the devices list)
  devices       list paired devices, agents included
  revoke <id>   unpair a device
  compact       fold the sync log into one snapshot (also done automatically)

web:
  /             your lists and notes in a browser; sign in with a pairing code
  /calendar/<token>.ics  tasks with a date, for calendar apps (made on the web page /calendar)
  /s/<token>    a shared list (links are made from the apps: list menu → Share)

environment:
  NOT_DB        database path (default /data/not.db)
  NOT_ADDR      listen address (default 0.0.0.0:8080)
  NOT_PUBLIC_URL  URL devices use to reach this server, for pairing QR codes
  NOT_DB_KEY    encrypts the databases at rest (or NOT_DB_KEY_FILE: a file holding it);
                an existing plain database is encrypted on first start with a key
  NOT_GITHUB_CLIENT_ID, NOT_GITHUB_CLIENT_SECRET, NOT_GITHUB_WEBHOOK_SECRET
                your GitHub App, to connect GitHub (docs/github-app.md); needs NOT_PUBLIC_URL";

#[tokio::main]
async fn main() -> ExitCode {
    let db_path = std::env::var("NOT_DB").unwrap_or_else(|_| "/data/not.db".into());
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let result = match args.as_slice() {
        [] | ["serve"] => serve(&db_path).await,
        ["pair"] => pair(&db_path, std::env::var("NOT_PUBLIC_URL").ok()),
        ["pair", url] => pair(&db_path, Some(url.to_string())),
        ["mcp"] => mcp(&db_path, std::env::var("NOT_PUBLIC_URL").ok(), "MCP"),
        ["mcp", url] => mcp(&db_path, Some(url.to_string()), "MCP"),
        ["mcp", url, name] => mcp(&db_path, Some(url.to_string()), name),
        ["devices"] => devices(&db_path),
        ["revoke", id] => revoke(&db_path, id),
        ["compact"] => compact(&db_path),
        ["-h" | "--help" | "help"] => {
            println!("{USAGE}");
            Ok(())
        }
        _ => {
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

type CliResult = Result<(), Box<dyn std::error::Error>>;

/// What encrypts the databases at rest: `NOT_DB_KEY`, or the file named by `NOT_DB_KEY_FILE`.
/// Losing the key loses the data: keep it with your backups.
fn db_key() -> Result<Option<String>, Box<dyn std::error::Error>> {
    let key = match (std::env::var("NOT_DB_KEY"), std::env::var("NOT_DB_KEY_FILE")) {
        (Ok(key), _) => Some(key),
        (_, Ok(file)) => Some(
            std::fs::read_to_string(&file)
                .map_err(|e| format!("NOT_DB_KEY_FILE {file}: {e}"))?
                .trim()
                .to_owned(),
        ),
        _ => None,
    }
    .filter(|k| !k.is_empty());
    Ok(key)
}

/// The log, for a command that may run beside the server.
fn open_log(db_path: &str) -> Result<AppState, Box<dyn std::error::Error>> {
    Ok(AppState::open_for_command(db_path, db_key()?.as_deref())?)
}

async fn serve(db_path: &str) -> CliResult {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()))
        .init();
    let addr: SocketAddr = std::env::var("NOT_ADDR")
        .unwrap_or_else(|_| "0.0.0.0:8080".into())
        .parse()
        .map_err(|e| format!("NOT_ADDR must be host:port: {e}"))?;

    let github = GithubConfig::from_vars(|name| std::env::var(name).ok())?;
    let mut state = AppState::open_with_key(db_path, db_key()?.as_deref())?;
    if let Some(config) = github {
        state = state.with_github(config);
        tokio::spawn(state.clone().follow_github());
    }
    if state.devices()?.is_empty() {
        tracing::info!("no devices paired yet: run `not-server pair` to get a pairing code");
    }
    let stop = stop_signal()?;
    let listener = tokio::net::TcpListener::bind(addr).await?;
    tracing::info!(%addr, db = %db_path, "not-server listening");
    let (tell_server, told) = tokio::sync::oneshot::channel::<()>();
    let app = not_server::router(state.clone());
    let mut server = tokio::spawn(async move {
        axum::serve(listener, app)
            .with_graceful_shutdown(async {
                let _ = told.await;
            })
            .await
    });
    tokio::select! {
        ended = &mut server => return Ok(ended??),
        () = stop => tracing::info!("stopping"),
    }
    let _ = tell_server.send(());
    let finish = async { tokio::join!(server, state.close_sockets()) };
    match tokio::time::timeout(STOP_TIMEOUT, finish).await {
        Ok((ended, ())) => ended??,
        Err(_) => tracing::warn!("some connections were still open: cut off"),
    }
    Ok(())
}

/// Resolves on Ctrl-C, or on SIGTERM: what `docker stop` and service managers send. Listens from
/// this call on, not from the first poll, so a signal during startup isn't missed.
#[cfg(unix)]
fn stop_signal() -> std::io::Result<impl Future<Output = ()>> {
    use tokio::signal::unix::{SignalKind, signal};
    let mut interrupt = signal(SignalKind::interrupt())?;
    let mut terminate = signal(SignalKind::terminate())?;
    Ok(async move {
        tokio::select! {
            _ = interrupt.recv() => {}
            _ = terminate.recv() => {}
        }
    })
}

/// Resolves on Ctrl-C; there is no SIGTERM here.
#[cfg(not(unix))]
fn stop_signal() -> std::io::Result<impl Future<Output = ()>> {
    Ok(async {
        let _ = tokio::signal::ctrl_c().await;
    })
}

fn pair(db_path: &str, public_url: Option<String>) -> CliResult {
    let code = open_log(db_path)?.create_pairing_code()?;
    println!("Pairing code: {}", code.code);
    println!(
        "Valid for {} minutes, for one device. In the app: Settings → Sync → Pair.",
        PAIRING_CODE_TTL.as_secs() / 60
    );
    if let Some(server_url) = public_url.filter(|u| !u.trim().is_empty()) {
        let link = PairingLink {
            server_url: server_url.trim().to_owned(),
            code: code.code,
        };
        // Light modules drawn in the terminal's foreground: right way round on dark terminals.
        let qr = QrCode::new(link.to_string())?
            .render::<Dense1x2>()
            .dark_color(Dense1x2::Light)
            .light_color(Dense1x2::Dark)
            .quiet_zone(true)
            .build();
        println!("\nOr scan with the Android app (Sync → Scan QR code):\n\n{qr}\n{link}");
    }
    Ok(())
}

/// A token for an AI agent, listed among the devices but only let in at `/mcp` (ADR 0034). Shown
/// this once: the server only keeps its hash.
fn mcp(db_path: &str, public_url: Option<String>, name: &str) -> CliResult {
    let url = public_url
        .map(|u| u.trim().to_owned())
        .filter(|u| !u.is_empty())
        .unwrap_or_else(|| "http://localhost:8080".into());
    let added = open_log(db_path)?.add_agent(name)?;
    let (id, token) = (added.device.id, added.token);
    println!(
        "Token for {} (device {id}, shown only now):\n\n    {token}\n\n\
         It lets an agent read and change all your tasks, notes and workouts.\n\
         To take it back: not-server revoke {id}\n\n\
         Claude Code:\n\n    {}",
        not_protocol::mcp_url(&url),
        not_protocol::claude_code_command(&url, &token),
    );
    Ok(())
}

/// Folds the log into a snapshot now (the server also does it by itself as the log grows).
fn compact(db_path: &str) -> CliResult {
    match open_log(db_path)?.compact()? {
        Some(c) => println!(
            "Compacted {} log rows ({} KB) into one snapshot ({} KB).",
            c.rows,
            c.bytes_before / 1024,
            c.bytes_after / 1024
        ),
        None => println!("Nothing to compact."),
    }
    Ok(())
}

fn devices(db_path: &str) -> CliResult {
    let devices = open_log(db_path)?.devices()?;
    if devices.is_empty() {
        println!("No devices paired. Run `not-server pair`.");
        return Ok(());
    }
    let width = devices
        .iter()
        .map(|d| d.name.chars().count())
        .max()
        .unwrap_or(0)
        .max(4);
    println!(
        "{:<4}  {:<width$}  {:<6}  {:<10}  LAST SEEN",
        "ID", "NAME", "KIND", "PAIRED"
    );
    for d in devices {
        let seen = d.last_seen_at.map_or_else(|| "never".into(), ago);
        println!(
            "{:<4}  {:<width$}  {:<6}  {:<10}  {seen}",
            d.id,
            d.name,
            if d.agent { "agent" } else { "device" },
            ago(d.created_at)
        );
    }
    Ok(())
}

fn revoke(db_path: &str, id: &str) -> CliResult {
    let id: i64 = id.parse().map_err(|_| format!("not a device id: {id}"))?;
    if !open_log(db_path)?.revoke(id)? {
        return Err(format!("no device {id}").into());
    }
    println!("Revoked device {id}.");
    Ok(())
}

fn ago(millis: i64) -> String {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64);
    match (now - millis).max(0) / 1000 {
        s if s < 60 => "just now".into(),
        s if s < 3600 => format!("{}m ago", s / 60),
        s if s < 86_400 => format!("{}h ago", s / 3600),
        s => format!("{}d ago", s / 86_400),
    }
}
