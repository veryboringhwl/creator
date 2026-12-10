use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use owo_colors::OwoColorize;

use crate::build::{Builder, BuilderOutcome, OutputIndex, watch_roots};
use crate::core::{BuildEnvironment, Error, Metadata, Plan, Result, util};

pub struct Workspace {
    modules: Vec<Module>,
    dep_graph: HashMap<String, Vec<String>>,
    rev_deps: HashMap<String, Vec<String>>,
}

struct Module {
    name: String,
    dir: PathBuf,
    builder: Builder,
}

impl Workspace {
    pub fn from_modules(module_dirs: &[PathBuf], env: Arc<BuildEnvironment>) -> Result<Self> {
        let mut modules = Vec::new();
        let mut dep_graph: HashMap<String, Vec<String>> = HashMap::new();
        let mut seen: HashMap<String, PathBuf> = HashMap::new();

        for dir in module_dirs {
            let dir = std::path::absolute(dir).map_err(|e| {
                crate::core::Error::Watch(format!("resolve {}: {e}", dir.display()))
            })?;
            let metadata_path = dir.join("metadata.json");
            let metadata: Metadata = util::read_json(&metadata_path)?;
            metadata.validate(&dir)?;
            let name = metadata.name.clone();
            if let Some(existing) = seen.get(&name) {
                return Err(crate::core::Error::Plan(format!(
                    "duplicate module name '{}': {} and {}",
                    name,
                    existing.display(),
                    dir.display(),
                )));
            }
            seen.insert(name.clone(), dir.clone());

            let deps: Vec<String> = metadata
                .dependencies
                .keys()
                .map(|id| id.as_str().to_string())
                .collect();
            dep_graph.insert(name.clone(), deps);

            let plan = Plan {
                metadata,
                source_dir: dir.clone(),
                output_dir: dir.clone(),
                env: env.clone(),
            };
            let builder = Builder::new(plan)?;
            modules.push(Module {
                name,
                dir: dir.clone(),
                builder,
            });
        }

        let mut rev_deps: HashMap<String, Vec<String>> = HashMap::new();
        for (name, deps) in &dep_graph {
            for dep in deps {
                rev_deps.entry(dep.clone()).or_default().push(name.clone());
            }
        }

        Ok(Self {
            modules,
            dep_graph,
            rev_deps,
        })
    }

    pub fn module_names(&self) -> Vec<&str> {
        self.modules.iter().map(|m| m.name.as_str()).collect()
    }

    pub fn build_all(&self) -> Result<BuildOutcomeMap> {
        let mut outcome = BuildOutcomeMap::new();
        let levels = self.build_levels()?;
        let num_levels = levels.len();
        let mut failures = Vec::new();
        for (i, level) in levels.iter().enumerate() {
            std::thread::scope(|s| {
                let handles: Vec<_> = level
                    .iter()
                    .map(|name| {
                        let module = self.find_module(name).expect("module missing");
                        s.spawn(move || (name.clone(), module.builder.run()))
                    })
                    .collect();
                for handle in handles {
                    let (name, result) = handle.join().expect("thread panicked");
                    match result {
                        Ok(build) => {
                            outcome.insert(name, build);
                        }
                        Err(err) => {
                            tracing::error!(%name, ?err, "module build failed");
                            failures.push(format!("{name}: {err:#}"));
                        }
                    }
                }
            });
            tracing::info!(level = i + 1, num_levels, "build level complete");
        }

        if failures.is_empty() {
            Ok(outcome)
        } else {
            Err(Error::Plan(format!(
                "{} module(s) failed to build:\n{}",
                failures.len(),
                failures.join("\n")
            )))
        }
    }

    fn build_levels(&self) -> Result<Vec<Vec<String>>> {
        let all = self.all_names_set();
        let mut remaining: HashSet<String> = all;
        let mut levels: Vec<Vec<String>> = Vec::new();

        while !remaining.is_empty() {
            let ready: Vec<String> = remaining
                .iter()
                .filter(|name| {
                    self.dep_graph
                        .get(*name)
                        .map(|deps| deps.iter().all(|d| !remaining.contains(d)))
                        .unwrap_or(true)
                })
                .cloned()
                .collect();

            if ready.is_empty() {
                let mut names: Vec<&String> = remaining.iter().collect();
                names.sort();
                return Err(Error::Plan(format!(
                    "dependency cycle among: {}",
                    names
                        .iter()
                        .map(|name| name.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                )));
            }

            for name in &ready {
                remaining.remove(name);
            }
            levels.push(ready);
        }

        Ok(levels)
    }

    pub fn watch(&self, debounce: Duration, initial: &BuildOutcomeMap) -> Result<()> {
        let mut outputs = OutputIndex::default();
        self.collect_outputs(initial, &mut outputs);

        let roots: Vec<PathBuf> = self
            .modules
            .iter()
            .map(|module| module.dir.clone())
            .collect();

        watch_roots(&roots, debounce, |paths| {
            let mut pending = PendingChanges::new();

            for path in paths {
                if self.ignored_path(&path, &outputs) {
                    continue;
                }

                if let Some(module) = self.find_module_for_path(&path) {
                    pending.add(module.name.clone(), path);
                }
            }

            if pending.is_empty() {
                return Ok(());
            }

            let directly_changed = pending.names();
            let patch_changed = pending.has_patch_source();
            let outcome = self.rebuild_cascade(pending, &directly_changed)?;
            self.collect_outputs(&outcome, &mut outputs);
            self.report(&outcome, &directly_changed);
            self.reload(&outcome, patch_changed);
            Ok(())
        })
    }

    fn ignored_path(&self, path: &Path, outputs: &OutputIndex) -> bool {
        if path.is_dir() || super::is_generated(path) || outputs.contains(path) {
            return true;
        }

        let Some(module) = self.find_module_for_path(path) else {
            return true;
        };

        if !path.exists() {
            return module.builder.graph().read().lookup(path).is_none();
        }

        false
    }

    fn collect_outputs(&self, outcome: &BuildOutcomeMap, outputs: &mut OutputIndex) {
        for (name, build) in outcome {
            let Some(module) = self.find_module(name) else {
                continue;
            };

            for rel in build.outputs() {
                outputs.insert(&module.dir.join(rel));
            }
        }
    }

    fn rebuild_cascade(
        &self,
        mut pending: PendingChanges,
        directly_changed: &HashSet<String>,
    ) -> Result<BuildOutcomeMap> {
        let changed = pending.drain();
        let affected = self.affected_closure(directly_changed);
        let order = self.topological_order_of(&affected);

        let mut outcome = BuildOutcomeMap::new();
        for name in &order {
            let module = self
                .find_module(name)
                .expect("module in rebuild order missing");
            let build = if let Some(paths) = changed.get(name) {
                self.upsert_and_run(module, paths)?
            } else {
                module.builder.run()?
            };
            outcome.insert(name.clone(), build);
        }

        Ok(outcome)
    }

    fn report(&self, outcome: &BuildOutcomeMap, directly_changed: &HashSet<String>) {
        let max_name = outcome.keys().map(|name| name.len()).max().unwrap_or(0);

        for (name, build) in outcome {
            let files = build.transpiled.len() + build.copied.len();

            if directly_changed.contains(name) {
                println!(
                    "{} {:<max_name$} {}",
                    "  Δ".yellow().bold(),
                    name.cyan(),
                    format!("{:>3} files", files).yellow(),
                );
            } else {
                println!(
                    "{} {:<max_name$} {}",
                    "  ∟".dimmed(),
                    name.dimmed(),
                    format!("{:>3} files", files).dimmed(),
                );
            }
        }
    }

    fn reload(&self, outcome: &BuildOutcomeMap, patch_changed: bool) {
        if patch_changed {
            tracing::info!(
                "patch source changed: page reload required because patches run before module factories execute"
            );
        }

        if patch_changed {
            if let Err(error) = opener::open("spotify:app:rpc:reload") {
                tracing::warn!(?error, "failed to trigger full reload");
            }
        } else {
            for name in outcome.keys() {
                let uri = format!("spotify:app:rpc:reload?module={name}");
                if let Err(error) = opener::open(&uri) {
                    tracing::warn!(%name, ?error, "failed to trigger reload");
                }
            }
        }
    }

    fn upsert_and_run(&self, module: &Module, paths: &HashSet<PathBuf>) -> Result<BuilderOutcome> {
        let mut node_ids = Vec::new();

        for path in paths {
            if path.exists() {
                match module.builder.upsert_node(path) {
                    Ok(Some(id)) => node_ids.push(id),
                    Ok(None) => {}
                    Err(error) => {
                        tracing::warn!(?error, path = %path.display(), "upsert node failed");
                    }
                }
            } else if module.builder.remove_node(path).is_some() {
                util::remove_if_exists(&module.builder.output_path_for_source(path))?;
            }
        }

        if node_ids.is_empty() {
            return Ok(BuilderOutcome::default());
        }

        module.builder.run_for(&node_ids)
    }

    fn find_module(&self, name: &str) -> Option<&Module> {
        self.modules.iter().find(|m| m.name == name)
    }

    fn find_module_for_path(&self, path: &Path) -> Option<&Module> {
        self.modules
            .iter()
            .find(|module| util::path_within(path, &module.dir))
    }

    fn all_names_set(&self) -> HashSet<String> {
        self.modules.iter().map(|m| m.name.clone()).collect()
    }

    fn affected_closure(&self, seeds: &HashSet<String>) -> HashSet<String> {
        let mut closure = seeds.clone();
        let mut queue: VecDeque<String> = seeds.iter().cloned().collect();
        while let Some(current) = queue.pop_front() {
            if let Some(dependents) = self.rev_deps.get(&current) {
                for dep in dependents {
                    if closure.insert(dep.clone()) {
                        queue.push_back(dep.clone());
                    }
                }
            }
        }
        closure
    }

    fn topological_order_of(&self, subset: &HashSet<String>) -> Vec<String> {
        let mut in_degree: HashMap<String, usize> = HashMap::new();
        for name in subset {
            let dep_count = self
                .dep_graph
                .get(name)
                .map(|deps| deps.iter().filter(|d| subset.contains(*d)).count())
                .unwrap_or(0);
            in_degree.insert(name.clone(), dep_count);
        }

        let mut queue: VecDeque<String> = in_degree
            .iter()
            .filter(|(_, deg)| **deg == 0)
            .map(|(m, _)| m.clone())
            .collect();
        let mut sorted = Vec::new();

        while let Some(name) = queue.pop_front() {
            sorted.push(name.clone());
            if let Some(dependents) = self.rev_deps.get(&name) {
                for dep in dependents {
                    if let Some(deg) = in_degree.get_mut(dep) {
                        *deg = deg.saturating_sub(1);
                        if *deg == 0 {
                            queue.push_back(dep.clone());
                        }
                    }
                }
            }
        }

        sorted
    }
}

struct PendingChanges {
    per_module: HashMap<String, HashSet<PathBuf>>,
}

impl PendingChanges {
    fn new() -> Self {
        Self {
            per_module: HashMap::new(),
        }
    }

    fn add(&mut self, module: String, path: PathBuf) {
        self.per_module.entry(module).or_default().insert(path);
    }

    fn is_empty(&self) -> bool {
        self.per_module.is_empty()
    }

    fn has_patch_source(&self) -> bool {
        self.per_module.values().flatten().any(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with("patches."))
                || path
                    .components()
                    .any(|component| component.as_os_str() == "patches")
        })
    }

    fn names(&self) -> HashSet<String> {
        self.per_module.keys().cloned().collect()
    }

    fn drain(&mut self) -> HashMap<String, HashSet<PathBuf>> {
        std::mem::take(&mut self.per_module)
    }
}

pub type BuildOutcomeMap = HashMap<String, BuilderOutcome>;
