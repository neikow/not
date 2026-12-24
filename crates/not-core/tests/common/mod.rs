#![allow(dead_code)]

use not_core::Store;
use not_protocol::{LoggedUpdate, PullResponse};

/// In-memory stand-in for the server log. Unlike the real server it also returns a store's own
/// updates, which must be harmless.
#[derive(Default)]
pub struct Log(Vec<LoggedUpdate>);

impl Log {
    pub fn updates(&self) -> &[LoggedUpdate] {
        &self.0
    }

    pub fn push(&mut self, store: &Store) {
        if let Some(out) = store.outgoing().unwrap() {
            for u in &out.request.updates {
                let seq = self.0.len() as u64 + 1;
                self.0.push(LoggedUpdate {
                    seq,
                    doc: u.doc.clone(),
                    data: u.data.clone(),
                });
            }
            store.ack_push(out, None).unwrap();
        }
    }

    pub fn pull(&self, store: &Store) {
        let since = store.pull_cursor().unwrap();
        let updates = self.0.iter().filter(|u| u.seq > since).cloned().collect();
        store
            .apply_pull(&PullResponse {
                updates,
                seq: self.0.len() as u64,
                more: false,
                ..Default::default()
            })
            .unwrap();
    }

    pub fn sync(&mut self, store: &Store) {
        self.push(store);
        self.pull(store);
    }
}

/// A fresh directory, removed when dropped.
pub struct TempDir(pub std::path::PathBuf);

impl TempDir {
    pub fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("not-core-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
