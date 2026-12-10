use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::build::{NodeId, SharedGraph, SourceKind, SourceNode, build_shared_graph};
use crate::core::{Plan, Result, util};
use crate::transpile::js::JsTranspiler;
use crate::transpile::{Transpile, TranspileContext, TranspileOutput};

#[derive(Debug, Default, Clone)]
pub struct BuilderOutcome {
    pub transpiled: Vec<PathBuf>,
    pub copied: Vec<PathBuf>,
}

impl BuilderOutcome {
    pub fn outputs(&self) -> impl Iterator<Item = &PathBuf> {
        self.transpiled.iter().chain(&self.copied)
    }
}

pub struct Builder {
    plan: Plan,
    graph: SharedGraph,
    js_transpiler: JsTranspiler,
}

impl Builder {
    pub fn new(plan: Plan) -> Result<Self> {
        let graph = build_shared_graph(&plan.source_dir)?;
        let js_transpiler = JsTranspiler::new();
        Ok(Self {
            plan,
            graph,
            js_transpiler,
        })
    }

    pub fn plan(&self) -> &Plan {
        &self.plan
    }

    pub fn source_dir(&self) -> &Path {
        &self.plan.source_dir
    }

    pub fn output_dir(&self) -> &Path {
        &self.plan.output_dir
    }

    pub fn graph(&self) -> SharedGraph {
        self.graph.clone()
    }

    pub fn replace_graph(&self, new_graph: crate::build::BuildGraph) {
        let mut guard = self.graph.write();
        *guard = new_graph;
    }

    pub fn upsert_node(&self, path: &Path) -> Result<Option<NodeId>> {
        if super::is_generated(path) || super::source::is_declaration(path) || !path.exists() {
            return Ok(None);
        }

        let mut guard = self.graph.write();
        Ok(Some(guard.upsert(&self.plan.source_dir, path)?))
    }

    pub fn remove_node(&self, path: &Path) -> Option<NodeId> {
        self.graph.write().remove_by_path(path)
    }

    pub fn run(&self) -> Result<BuilderOutcome> {
        let node_ids: Vec<NodeId> = self.graph.read().ids().collect();
        self.run_for(&node_ids)
    }

    pub fn run_for(&self, node_ids: &[NodeId]) -> Result<BuilderOutcome> {
        util::ensure_dir(&self.plan.output_dir)?;
        let dep_timestamps = self.resolve_dependency_timestamps();
        let ctx = TranspileContext::new(
            self.plan.env.clone(),
            self.module_hash(),
            self.plan.metadata.name.clone(),
            dep_timestamps,
        );
        let mut outcome = BuilderOutcome::default();
        {
            let graph = self.graph.read();
            for &id in node_ids {
                let node = graph.node(id)?;
                if !self.should_process(node) {
                    continue;
                }
                self.process_node(node, &ctx, &mut outcome)?;
            }
        }
        self.write_timestamp(ctx.timestamp)?;
        Ok(outcome)
    }

    fn write_timestamp(&self, timestamp: u128) -> Result<()> {
        let path = self.plan.output_dir.join("timestamp");
        util::write_text(&path, &timestamp.to_string())?;
        Ok(())
    }

    fn resolve_dependency_timestamps(&self) -> HashMap<String, u128> {
        let mut dep_timestamps = HashMap::new();
        let Some(modules_dir) = self.plan.source_dir.parent() else {
            return dep_timestamps;
        };
        for dep_name in self.plan.metadata.dependencies.keys() {
            let dep_dir = modules_dir.join(dep_name.as_str());
            let ts_path = dep_dir.join("timestamp");
            if let Ok(contents) = std::fs::read_to_string(&ts_path)
                && let Ok(ts) = contents.trim().parse::<u128>()
            {
                dep_timestamps.insert(dep_name.as_str().to_string(), ts);
            }
        }
        dep_timestamps
    }

    fn should_process(&self, node: &SourceNode) -> bool {
        !super::is_generated(&node.path)
    }

    fn process_node(
        &self,
        node: &SourceNode,
        ctx: &TranspileContext,
        outcome: &mut BuilderOutcome,
    ) -> Result<()> {
        if matches!(node.kind, SourceKind::Css | SourceKind::Other) {
            self.copy_asset(node)?;
            outcome.copied.push(node.rel_path.clone());
            return Ok(());
        }

        let output: TranspileOutput = self.transpiler_for(node.kind).transpile(node, ctx)?;
        let code = generated_source(node.kind, output.code);
        self.write_bytes(node, code.as_bytes())?;
        outcome.transpiled.push(self.output_rel_path(node));
        Ok(())
    }

    fn transpiler_for(&self, kind: SourceKind) -> &dyn Transpile {
        match kind {
            SourceKind::Js
            | SourceKind::Ts
            | SourceKind::Tsx
            | SourceKind::Jsx
            | SourceKind::Mjs
            | SourceKind::Mts => &self.js_transpiler,
            SourceKind::Css | SourceKind::Other => {
                unreachable!("assets are handled before transpile dispatch")
            }
        }
    }

    fn write_bytes(&self, node: &SourceNode, bytes: &[u8]) -> Result<()> {
        let dest = self.output_path(node);
        util::write_bytes(&dest, bytes)
    }

    fn copy_asset(&self, node: &SourceNode) -> Result<()> {
        let dest = self.plan.output_dir.join(&node.rel_path);
        if dest == node.path {
            return Ok(());
        }

        util::ensure_parent(&dest)?;
        std::fs::copy(&node.path, &dest).map_err(|source| crate::core::Error::io(&dest, source))?;
        Ok(())
    }

    fn output_rel_path(&self, node: &SourceNode) -> PathBuf {
        let mut rel = node.rel_path.clone();

        if let Some(extension) = node.kind.output_extension() {
            rel.set_extension(extension);
        }

        rel
    }

    fn output_path(&self, node: &SourceNode) -> PathBuf {
        self.plan.output_dir.join(self.output_rel_path(node))
    }

    pub fn output_path_for_source(&self, source: &Path) -> PathBuf {
        let rel = source.strip_prefix(&self.plan.source_dir).unwrap_or(source);
        let mut out = self.plan.output_dir.join(rel);

        if let Some(extension) = SourceKind::from_path(source).output_extension() {
            out.set_extension(extension);
        }

        out
    }

    fn module_hash(&self) -> u128 {
        let graph = self.graph.read();
        let mut nodes: Vec<&SourceNode> = graph
            .iter()
            .filter(|node| !super::is_generated(&node.path))
            .collect();
        nodes.sort_by(|a, b| a.rel_path.cmp(&b.rel_path));

        let mut hasher = blake3::Hasher::new();
        hasher.update(&[
            u8::from(self.plan.env.dev),
            u8::from(self.plan.env.source_map),
            u8::from(self.plan.env.react_compiler),
        ]);

        for node in nodes {
            hasher.update(node.rel_path.to_string_lossy().as_bytes());
            hasher.update(node.content_hash.as_bytes());
        }

        let hash = hasher.finalize();
        u128::from_be_bytes(
            hash.as_bytes()[..16]
                .try_into()
                .expect("blake3 digest is 32 bytes"),
        )
    }
}

pub fn generated_source(kind: SourceKind, code: String) -> String {
    match kind {
        SourceKind::Ts | SourceKind::Tsx | SourceKind::Jsx | SourceKind::Mjs | SourceKind::Mts => {
            format!("// {}\n{code}", crate::build::GENERATED_MARKER)
        }
        SourceKind::Js | SourceKind::Css => code,
        SourceKind::Other => code,
    }
}
