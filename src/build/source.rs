use std::path::{Path, PathBuf};

use walkdir::WalkDir;

use crate::build::{BuildGraph, ContentHash, NodeId, SharedGraph, SourceKind, SourceNode};
use crate::core::{Error, Result};

pub fn is_declaration(path: &Path) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.ends_with(".d.ts"))
}

pub fn node_from_path(root: &Path, path: &Path) -> Result<SourceNode> {
    let kind = SourceKind::from_path(path);
    let rel_path = path.strip_prefix(root).unwrap_or(path).to_path_buf();

    let (content_hash, content) = if kind == SourceKind::Other {
        (ContentHash::from_file(path)?, String::new())
    } else {
        let content = std::fs::read_to_string(path).map_err(|source| Error::io(path, source))?;
        (ContentHash::from_bytes(content.as_bytes()), content)
    };

    Ok(SourceNode {
        id: NodeId(0),
        path: path.to_path_buf(),
        rel_path,
        kind,
        content_hash,
        content,
    })
}

fn is_ignored_dir(path: &Path) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| matches!(name, ".git" | "node_modules" | "dist" | ".cache"))
}

pub fn walk(root: &Path) -> Result<Vec<PathBuf>> {
    let mut out = Vec::new();
    let iter = WalkDir::new(root)
        .into_iter()
        .filter_entry(|entry| !entry.file_type().is_dir() || !is_ignored_dir(entry.path()));
    for entry in iter {
        let entry = entry.map_err(|source| Error::io(root, source.into()))?;
        let path = entry.path();
        if entry.file_type().is_file() && !is_declaration(path) && !super::is_generated(path) {
            out.push(path.to_path_buf());
        }
    }
    out.sort();
    Ok(out)
}

pub fn build_graph(root: &Path) -> Result<BuildGraph> {
    let mut graph = BuildGraph::new();
    for path in walk(root)? {
        read_into(&mut graph, root, &path)?;
    }
    Ok(graph)
}

pub fn build_shared_graph(root: &Path) -> Result<SharedGraph> {
    Ok(SharedGraph::new(build_graph(root)?))
}

pub fn read_into(graph: &mut BuildGraph, root: &Path, path: &Path) -> Result<()> {
    graph.insert(node_from_path(root, path)?)?;
    Ok(())
}
