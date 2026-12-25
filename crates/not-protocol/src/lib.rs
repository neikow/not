//! Wire types shared by `not-core` (client) and `not-server`.
//!
//! The server treats `data` as opaque bytes: it never decodes Loro updates. Every endpoint except
//! `/pair` needs `Authorization: Bearer <device token>`; the server knows which device is calling.

use std::fmt;

use serde::{Deserialize, Serialize};

/// Server-assigned position in the global update log. Strictly increasing.
pub type Seq = u64;

pub const API_PREFIX: &str = "/v1";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PushRequest {
    pub updates: Vec<DocUpdate>,
    /// The last place in the log the device saw. If the log isn't the one it saw, the server
    /// appends nothing and answers with `reset`. Apps from before ADR 0035 don't send it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub log: Option<LogPosition>,
}

/// A place in the update log that can still be recognised after the server's files were put back
/// from an older copy (ADR 0035).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogPosition {
    /// Random id of the server run (one per start) that gave out `seq`. `None` from a device that
    /// only knows a cursor, from a server too old to say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run: Option<String>,
    /// The log's head at that moment.
    pub seq: Seq,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DocUpdate {
    /// Document id, e.g. `workspace` or `note:<id>`.
    pub doc: String,
    #[serde(with = "b64")]
    pub data: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PushResponse {
    /// Seq of the last appended update (or the current head if nothing was appended).
    pub seq: Seq,
    /// Where the log is now. Absent from servers from before ADR 0035.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub log: Option<LogPosition>,
    /// The log lost what the device saw: nothing was appended. Forget the cursor and what the
    /// server had, then push everything and pull from the start.
    #[serde(default, skip_serializing_if = "is_false")]
    pub reset: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullQuery {
    pub since: Seq,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<u32>,
    /// [`LogPosition::run`] and [`LogPosition::seq`] of the last place the device saw, flat
    /// because this travels as a query string.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seen: Option<Seq>,
}

impl PullQuery {
    /// The last place in the log the device says it saw.
    pub fn position(&self) -> Option<LogPosition> {
        self.seen.map(|seq| LogPosition {
            run: self.run.clone(),
            seq,
        })
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullResponse {
    /// Updates pushed by the calling device are omitted.
    pub updates: Vec<LoggedUpdate>,
    /// Cursor to resume from. Can be ahead of the last returned update when updates were skipped.
    pub seq: Seq,
    pub more: bool,
    /// As in [`PushResponse`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub log: Option<LogPosition>,
    /// As in [`PushResponse`]: `updates` is empty then.
    #[serde(default, skip_serializing_if = "is_false")]
    pub reset: bool,
}

fn is_false(b: &bool) -> bool {
    !b
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LoggedUpdate {
    pub seq: Seq,
    pub doc: String,
    #[serde(with = "b64")]
    pub data: Vec<u8>,
}

/// Sent by the server over `/v1/ws` after every push.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Poke {
    pub seq: Seq,
}

/// `POST /pair` (no token): trades a one-time pairing code for a device token.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PairRequest {
    /// As shown to the user, e.g. `7KQ2M-X9CHD`. Case, dashes and spaces don't matter.
    pub code: String,
    /// Shown in the device list, e.g. "MacBook Air".
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PairResponse {
    pub device: DeviceInfo,
    /// Secret bearer token for this device. The server only keeps its hash.
    pub token: String,
}

/// `POST /pairings`: a fresh code another device can pair with.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PairingCode {
    pub code: String,
    /// Unix millis.
    pub expires_at: i64,
}

/// `POST /agents`: lets an AI agent in (ADR 0034). It's listed among the devices, and the answer is
/// a [`PairResponse`], as if it had paired, but its token only opens `/mcp`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AddAgent {
    /// Shown in the device list, e.g. "Claude Code".
    pub name: String,
}

/// Where a server answers AI agents, from the URL a device syncs with.
pub fn mcp_url(server_url: &str) -> String {
    format!("{}/mcp", server_url.trim_end_matches('/'))
}

/// What to run in a terminal for Claude Code to use the server.
pub fn claude_code_command(server_url: &str, token: &str) -> String {
    format!(
        "claude mcp add --scope user --transport http not {} --header \"Authorization: Bearer {token}\"",
        mcp_url(server_url)
    )
}

/// `GET /devices` returns all paired devices; `DELETE /devices/{id}` revokes one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceInfo {
    pub id: i64,
    pub name: String,
    /// Unix millis.
    pub created_at: i64,
    /// Unix millis; updated at most once a minute.
    pub last_seen_at: Option<i64>,
    /// An AI agent, whose token only opens `/mcp`. Left out for the others, and by older servers.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub agent: bool,
}

/// A link that shows one task list in a browser, to anyone who has it: `<server>/s/<token>`.
/// `GET /shares` lists them, `POST /shares` makes one, `DELETE /shares/{id}` revokes it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShareInfo {
    pub id: i64,
    pub list_id: String,
    /// Visitors can tick tasks off and add new ones (never delete or rename); else read only.
    pub can_edit: bool,
    pub token: String,
    /// Unix millis.
    pub created_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreateShare {
    pub list_id: String,
    pub can_edit: bool,
}

/// The owner's GitHub, for making issues (`GET /github`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GithubStatus {
    /// Who is signed in; `None` when GitHub isn't connected, or has to be again.
    pub account: Option<String>,
    /// Where the app is installed, by name.
    pub repos: Vec<GithubRepoInfo>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GithubRepoInfo {
    /// GitHub's.
    pub id: i64,
    /// `owner/name`.
    pub name: String,
    pub private: bool,
}

/// GitHub as the owner sets it up (`GET /github/settings`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GithubSettings {
    /// Whether the server has a GitHub App to connect with.
    pub available: bool,
    /// Who is connected, also when they have to sign in again.
    pub login: Option<String>,
    /// GitHub no longer accepts the sign-in.
    pub signed_out: bool,
    /// Unix millis; `None` until the first check since the server started.
    pub checked_at: Option<i64>,
    /// What went wrong at that check.
    pub problem: Option<String>,
    /// Where the app is installed, by name.
    pub repos: Vec<GithubRepoChoice>,
    /// The owner's personal access token, if they gave one. Servers from before it don't say.
    #[serde(default)]
    pub token: Option<GithubTokenInfo>,
}

/// About the token that reads private repositories without the app; never the token itself.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GithubTokenInfo {
    /// Reaches every repository of the owner's, code included; else only what it was made for.
    pub classic: bool,
    /// GitHub no longer accepts it: expired, or deleted there.
    pub refused: bool,
    /// What went wrong at the last check, when it's something else.
    pub problem: Option<String>,
}

/// `PUT /github/token`, answered with [`GithubSettings`]. No `Debug`, so that it isn't logged by accident.
#[derive(Clone, Serialize, Deserialize)]
pub struct SetGithubToken {
    pub token: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GithubRepoChoice {
    /// GitHub's.
    pub id: i64,
    /// `owner/name`.
    pub name: String,
    pub private: bool,
    /// Every open issue comes in, not only the owner's.
    pub all_issues: bool,
}

/// `PUT /github/repos/{id}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChooseGithubRepo {
    pub all_issues: bool,
}

/// Where a browser signs in to GitHub (`POST /github/connect`). Works once, for ten minutes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GithubSignIn {
    pub url: String,
}

/// `POST /github/disconnect`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GithubDisconnected {
    /// Whether GitHub confirmed that the app's access is gone.
    pub confirmed: bool,
}

/// Opens an issue from a task and links them (`POST /github/issues`, answered with [`CreatedIssue`]).
/// Asking again for the same task never opens a second one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreateIssue {
    pub task_id: String,
    pub repo_id: i64,
    /// As the user saw them.
    pub title: String,
    pub body: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreatedIssue {
    /// `owner/name#12`.
    pub name: String,
    pub url: String,
}

/// Where a share link points, from the server URL a device syncs with.
pub fn share_url(server_url: &str, token: &str) -> String {
    format!("{}/s/{token}", server_url.trim_end_matches('/'))
}

/// What a pairing QR code holds: `not://pair?server=<url>&code=<code>`. Scanning one fills in both
/// fields a new device needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PairingLink {
    pub server_url: String,
    pub code: String,
}

impl PairingLink {
    const PREFIX: &str = "not://pair?";

    /// `None` unless `text` is a pairing link with both fields.
    pub fn parse(text: &str) -> Option<Self> {
        let query = text.trim().strip_prefix(Self::PREFIX)?;
        let (mut server_url, mut code) = (None, None);
        for (key, value) in form_urlencoded::parse(query.as_bytes()) {
            match &*key {
                "server" => server_url = Some(value.into_owned()),
                "code" => code = Some(value.into_owned()),
                _ => {}
            }
        }
        Some(Self {
            server_url: server_url.filter(|s| !s.is_empty())?,
            code: code.filter(|c| !c.is_empty())?,
        })
    }
}

impl fmt::Display for PairingLink {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let query = form_urlencoded::Serializer::new(String::new())
            .append_pair("server", &self.server_url)
            .append_pair("code", &self.code)
            .finish();
        write!(f, "{}{query}", Self::PREFIX)
    }
}

mod b64 {
    use base64::{Engine, engine::general_purpose::STANDARD};
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(bytes: &[u8], s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&STANDARD.encode(bytes))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<u8>, D::Error> {
        let s = String::deserialize(d)?;
        STANDARD.decode(s).map_err(serde::de::Error::custom)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn update_data_is_base64_on_the_wire() {
        let u = DocUpdate {
            doc: "workspace".into(),
            data: vec![0, 1, 254, 255],
        };
        let json = serde_json::to_string(&u).unwrap();
        assert_eq!(json, r#"{"doc":"workspace","data":"AAH+/w=="}"#);
        assert_eq!(serde_json::from_str::<DocUpdate>(&json).unwrap(), u);
    }

    /// Apps update by themselves and servers by hand, so either side may be from before ADR 0035.
    #[test]
    fn log_positions_are_optional_on_the_wire() {
        let push: PushRequest = serde_json::from_str(r#"{"updates":[]}"#).unwrap();
        assert_eq!(push.log, None);
        assert_eq!(serde_json::to_string(&push).unwrap(), r#"{"updates":[]}"#);
        let pushed: PushResponse = serde_json::from_str(r#"{"seq":3}"#).unwrap();
        assert_eq!((pushed.log.as_ref(), pushed.reset), (None, false));
        assert_eq!(serde_json::to_string(&pushed).unwrap(), r#"{"seq":3}"#);
        let query: PullQuery = serde_json::from_str(r#"{"since":3}"#).unwrap();
        assert_eq!(query.position(), None);
        assert_eq!(serde_json::to_string(&query).unwrap(), r#"{"since":3}"#);
        let pulled: PullResponse = serde_json::from_str(r#"{"updates":[],"seq":3,"more":false}"#).unwrap();
        assert_eq!((pulled.log.as_ref(), pulled.reset), (None, false));
        assert_eq!(
            serde_json::to_string(&pulled).unwrap(),
            r#"{"updates":[],"seq":3,"more":false}"#
        );
    }

    #[test]
    fn agents_are_told_where_to_connect() {
        assert_eq!(
            claude_code_command("https://not.example/", "abc"),
            "claude mcp add --scope user --transport http not https://not.example/mcp --header \"Authorization: Bearer abc\""
        );
    }

    #[test]
    fn pairing_links_round_trip() {
        let link = PairingLink {
            server_url: "https://not.example.ts.net:8443/x?y=1".into(),
            code: "7KQ2M-X9CHD".into(),
        };
        let text = link.to_string();
        assert_eq!(
            text,
            "not://pair?server=https%3A%2F%2Fnot.example.ts.net%3A8443%2Fx%3Fy%3D1&code=7KQ2M-X9CHD"
        );
        assert_eq!(PairingLink::parse(&format!(" {text}\n")), Some(link));
        assert_eq!(
            PairingLink::parse("not://pair?server=https%3A%2F%2Fa&code="),
            None
        );
        assert_eq!(PairingLink::parse("https://example.com/?server=a&code=b"), None);
    }
}

// ---- images ----

/// How a note points at an image: `![](not-image:<id>)` on a line of its own.
pub const IMAGE_SCHEME: &str = "not-image:";

/// Image kinds notes carry, by file extension.
pub const IMAGE_EXTENSIONS: [&str; 4] = ["jpg", "png", "webp", "gif"];

/// An image's id: the SHA-256 of its bytes in hex, then its kind's extension
/// (`9f86d0….jpg`). Content-addressed, so the same picture is stored and synced once, and the
/// server can check an upload is what its name says. `None` for bytes that aren't a known kind.
pub fn image_id(bytes: &[u8]) -> Option<String> {
    use sha2::{Digest, Sha256};
    let ext = image_extension(bytes)?;
    let hash = Sha256::digest(bytes);
    let hex: String = hash.iter().map(|b| format!("{b:02x}")).collect();
    Some(format!("{hex}.{ext}"))
}

/// Looks like an image id (no hashing): 64 lowercase hex digits, a dot, a known extension.
pub fn is_image_id(id: &str) -> bool {
    id.split_once('.').is_some_and(|(hash, ext)| {
        hash.len() == 64
            && hash.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
            && IMAGE_EXTENSIONS.contains(&ext)
    })
}

/// The MIME type for an image id's extension.
pub fn image_mime(id: &str) -> &'static str {
    match id.rsplit('.').next() {
        Some("png") => "image/png",
        Some("webp") => "image/webp",
        Some("gif") => "image/gif",
        _ => "image/jpeg",
    }
}

/// From the file's magic bytes.
fn image_extension(bytes: &[u8]) -> Option<&'static str> {
    match bytes {
        [0xFF, 0xD8, 0xFF, ..] => Some("jpg"),
        [0x89, b'P', b'N', b'G', ..] => Some("png"),
        [b'G', b'I', b'F', b'8', ..] => Some("gif"),
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => Some("webp"),
        _ => None,
    }
}

#[cfg(test)]
mod image_tests {
    use super::*;

    #[test]
    fn ids_name_the_bytes() {
        let png = b"\x89PNG\r\n\x1a\nrest";
        let id = image_id(png).unwrap();
        assert!(id.ends_with(".png") && is_image_id(&id));
        assert_eq!(image_id(png), Some(id), "same bytes, same id");
        assert_eq!(image_id(b"not an image"), None);
        assert!(!is_image_id("../etc/passwd.png"));
        assert!(!is_image_id(&format!("{}.exe", "a".repeat(64))));
    }
}
