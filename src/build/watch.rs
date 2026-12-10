use std::collections::HashSet;
use std::path::Path;
use std::time::Duration;

use crate::build::{Builder, BuilderOutcome, NodeId, OutputIndex, watch_roots};
use crate::core::{Result, remove_if_exists};

pub struct WatchOptions {
    pub debounce: Duration,
    pub module: Option<String>,
}

pub fn watch(builder: &Builder, options: WatchOptions, initial: &BuilderOutcome) -> Result<()> {
    let module = options
        .module
        .unwrap_or_else(|| builder.plan().metadata.name.clone());
    let mut outputs = OutputIndex::default();
    for rel in initial.outputs() {
        outputs.insert(&builder.output_dir().join(rel));
    }

    watch_roots(
        &[builder.source_dir().to_path_buf()],
        options.debounce,
        |paths| {
            let mut affected = HashSet::new();
            let mut removed = false;

            for path in paths {
                if ignored(&path, builder, &outputs) {
                    continue;
                }

                if path.exists() {
                    if let Some(id) = builder.upsert_node(&path)? {
                        affected.insert(id);
                    }
                } else if builder.remove_node(&path).is_some() {
                    let output = builder.output_path_for_source(&path);
                    remove_if_exists(&output)?;
                    outputs.insert(&output);
                    removed = true;
                }
            }

            if affected.is_empty() && !removed {
                return Ok(());
            }

            if !affected.is_empty() {
                let node_ids: Vec<NodeId> = affected.into_iter().collect();
                let outcome = builder.run_for(&node_ids)?;
                for rel in outcome.outputs() {
                    outputs.insert(&builder.output_dir().join(rel));
                }
                tracing::info!(?outcome, "watch build done");
            }

            reload_module(&module);
            Ok(())
        },
    )
}

fn ignored(path: &Path, builder: &Builder, outputs: &OutputIndex) -> bool {
    if path.is_dir() || super::is_generated(path) || outputs.contains(path) {
        return true;
    }

    if !crate::core::util::path_within(path, builder.source_dir()) {
        return true;
    }

    if !path.exists() {
        return builder.graph().read().lookup(path).is_none();
    }

    false
}

fn reload_module(name: &str) {
    let uri = format!("spotify:app:rpc:reload?module={name}");

    match opener::open(&uri) {
        Ok(()) => tracing::info!(%name, "reload requested"),
        Err(e) => tracing::warn!(%name, ?e, "failed to request reload"),
    }
}
