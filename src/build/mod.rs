use std::path::Path;

pub mod builder;
pub mod graph;
pub mod source;
pub mod watch;
pub mod watcher;
pub mod workspace;

pub use builder::{Builder, BuilderOutcome};
pub use graph::{BuildGraph, ContentHash, NodeId, SharedGraph, SourceKind, SourceNode};
pub use source::{build_graph, build_shared_graph, read_into, walk};
pub use watch::{WatchOptions, watch};
pub use watcher::{OutputIndex, watch_roots};
pub use workspace::{BuildOutcomeMap, Workspace};

pub const GENERATED_MARKER: &str = "@spicetify/generated";

pub fn is_generated(path: &Path) -> bool {
    if path.is_dir() {
        return true;
    }

    if path.file_name().and_then(|name| name.to_str()) == Some("timestamp") {
        return true;
    }

    match path.extension().and_then(|ext| ext.to_str()) {
        Some("map") => true,
        Some("js" | "css") => has_source_sibling(path) || has_generated_marker(path),
        _ => false,
    }
}

pub fn has_source_sibling(path: &Path) -> bool {
    match path.extension().and_then(|ext| ext.to_str()) {
        Some("js") => ["ts", "tsx", "jsx", "mjs", "mts"]
            .iter()
            .any(|ext| path.with_extension(ext).exists()),
        _ => false,
    }
}

fn has_generated_marker(path: &Path) -> bool {
    use std::io::Read;

    let Ok(mut file) = std::fs::File::open(path) else {
        return false;
    };

    let mut header = [0u8; 64];
    let Ok(read) = file.read(&mut header) else {
        return false;
    };

    std::str::from_utf8(&header[..read]).is_ok_and(|text| text.contains(GENERATED_MARKER))
}
