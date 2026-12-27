//! Keeps the visitor id YouTube gave us between launches. Without it, the first search or
//! album of every launch waits for the YouTube Music home page just to get one.

use std::path::PathBuf;
use std::sync::{Arc, RwLock};
use std::time::Duration;

use rustypipe::client::RustyPipeQuery;

use crate::YtmClient;

const REFRESH_AFTER: Duration = Duration::from_secs(7 * 24 * 60 * 60);
/// Leaves the network to the first screen before asking for a new id.
const REFRESH_DELAY: Duration = Duration::from_secs(3);

pub(crate) type SavedVisitor = Arc<RwLock<Option<String>>>;

impl YtmClient {
    /// Uses the visitor id in `path` from now on, and fetches one in the background when
    /// there is none or it has become old.
    pub fn keep_visitor(&self, rt: &tokio::runtime::Handle, path: PathBuf) {
        let saved = std::fs::read_to_string(&path)
            .map(|s| s.trim().to_string())
            .ok()
            .filter(|s| !s.is_empty());
        let fresh = std::fs::metadata(&path)
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.elapsed().ok())
            .is_some_and(|age| age < REFRESH_AFTER);
        let has_saved = saved.is_some();
        self.set_visitor(saved);
        if has_saved && fresh {
            return;
        }
        let client = self.clone();
        rt.spawn(async move {
            if has_saved {
                tokio::time::sleep(REFRESH_DELAY).await;
            }
            match client.rp.query().get_visitor_data(true).await {
                Ok(id) => {
                    let _ = std::fs::write(&path, &id);
                    client.set_visitor(Some(id));
                }
                Err(e) => eprintln!("[llm] visitor id: {e}"),
            }
        });
    }

    pub(crate) fn query(&self) -> RustyPipeQuery {
        let saved = self.visitor.read().ok().and_then(|v| v.clone());
        self.rp.query().visitor_data_opt(saved)
    }

    pub(crate) fn set_visitor(&self, id: Option<String>) {
        if let Ok(mut v) = self.visitor.write() {
            *v = id;
        }
    }
}
