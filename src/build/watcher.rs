use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::mpsc::channel;
use std::time::Duration;

use notify::{EventKind, RecursiveMode};
use notify_debouncer_full::{DebounceEventResult, new_debouncer};
use tracing::{error, warn};

use crate::core::{Error, Result, util};

#[derive(Default)]
pub struct OutputIndex {
    keys: HashSet<String>,
}

impl OutputIndex {
    pub fn insert(&mut self, path: &Path) {
        self.keys.insert(util::path_key(path));
    }

    pub fn contains(&self, path: &Path) -> bool {
        self.keys.contains(&util::path_key(path))
    }
}

pub fn watch_roots(
    roots: &[PathBuf],
    debounce: Duration,
    mut on_batch: impl FnMut(Vec<PathBuf>) -> Result<()>,
) -> Result<()> {
    if roots.is_empty() {
        return Err(Error::Watch("no module directories to watch".into()));
    }

    let (tx, rx) = channel();
    let mut debouncer = new_debouncer(debounce, None, move |result: DebounceEventResult| {
        if let Err(error) = tx.send(result) {
            tracing::warn!(%error, "create watcher event receiver dropped");
        }
    })
    .map_err(|error| Error::Watch(error.to_string()))?;

    for root in roots {
        debouncer
            .watch(root, RecursiveMode::Recursive)
            .map_err(|error| Error::Watch(format!("watch {}: {error}", root.display())))?;
    }

    for result in rx {
        match result {
            Ok(events) => {
                let mut paths: Vec<PathBuf> = events
                    .into_iter()
                    .filter(|event| {
                        matches!(
                            event.event.kind,
                            EventKind::Modify(_) | EventKind::Create(_) | EventKind::Remove(_)
                        )
                    })
                    .flat_map(|event| event.event.paths)
                    .collect();
                paths.sort();
                paths.dedup();
                tracing::debug!(?paths, "watch batch");
                if let Err(error) = on_batch(paths) {
                    error!(?error, "watch batch failed");
                }
            }
            Err(errors) => {
                for error in errors {
                    warn!(?error, "filesystem watch error");
                }
            }
        }
    }

    Err(Error::Watch("file watcher channel closed".into()))
}
