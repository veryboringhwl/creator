use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use rayon::prelude::*;
use serde::Serialize;
use sha2::{Digest, Sha256};
use walkdir::WalkDir;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

use crate::build::{Builder, BuilderOutcome, Workspace};
use crate::core::env::BuildEnvironment;
use crate::core::metadata::Metadata;
use crate::core::{Error, Plan, Result, util};

#[derive(Debug)]
pub struct ReleaseSpec {
    pub inputs: Vec<PathBuf>,
    pub output_dir: PathBuf,
    pub catalog: Option<PathBuf>,
    pub dev: bool,
    pub react_compiler: bool,
    pub download_base_url: Option<String>,
    pub recommended: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct ArtifactEntry {
    pub id: String,
    pub version: String,
    pub zip: String,
    pub checksum: String,
    pub metadata: serde_json::Value,
}

#[derive(Debug, Serialize)]
pub struct FailedEntry {
    pub dir: String,
    pub error: String,
}

#[derive(Debug, Serialize)]
pub struct ReleaseManifest {
    pub artifacts: Vec<ArtifactEntry>,
    pub failed: Vec<FailedEntry>,
    pub recommended: Vec<String>,
    pub vault: Option<String>,
}

pub fn run(spec: ReleaseSpec) -> Result<ReleaseManifest> {
    util::ensure_dir(&spec.output_dir)?;

    let inputs = if spec.inputs.is_empty() {
        discover_module_dirs(Path::new("modules"))?
    } else {
        spec.inputs
    };

    let env = Arc::new(BuildEnvironment::current(
        spec.dev,
        false,
        spec.react_compiler,
    ));
    Workspace::from_modules(&inputs, env)?.build_all()?;
    let results: Vec<(PathBuf, Result<ArtifactEntry>)> = inputs
        .par_iter()
        .map(|input| {
            let result = build_and_zip(input, &spec.output_dir, spec.dev, spec.react_compiler);
            (input.clone(), result)
        })
        .collect();

    let mut artifacts = Vec::new();
    let mut failed = Vec::new();
    for (input, result) in results {
        match result {
            Ok(entry) => artifacts.push(entry),
            Err(err) => failed.push(FailedEntry {
                dir: input.display().to_string(),
                error: format!("{err:#}"),
            }),
        }
    }

    let vault = if failed.is_empty() {
        match spec.download_base_url.as_deref().map(|base| {
            write_vault(
                &spec.output_dir,
                &artifacts,
                base,
                &spec.recommended,
                spec.catalog.as_deref(),
            )
            .map(|path| path.display().to_string())
        }) {
            Some(Ok(path)) => Some(path),
            Some(Err(error)) => return Err(error),
            None => None,
        }
    } else {
        None
    };

    Ok(ReleaseManifest {
        artifacts,
        failed,
        recommended: spec.recommended,
        vault,
    })
}

fn discover_module_dirs(root: &Path) -> Result<Vec<PathBuf>> {
    let entries = fs::read_dir(root).map_err(|source| Error::io(root, source))?;
    let mut dirs = Vec::new();
    for entry in entries {
        let entry = entry?;
        let path = entry.path();
        if path.is_dir() {
            dirs.push(path);
        }
    }
    Ok(dirs)
}

fn build_and_zip(
    input_dir: &Path,
    output_root: &Path,
    dev: bool,
    react_compiler: bool,
) -> Result<ArtifactEntry> {
    let metadata_path = input_dir.join("metadata.json");
    let metadata: Metadata = util::read_json(&metadata_path)?;
    metadata.validate(input_dir)?;
    let metadata_value: serde_json::Value = util::read_json_value(&metadata_path)?;

    let identifier = metadata.name.clone();
    let full_version = metadata.version.clone();

    let scratch_dir = output_root.join(format!(
        ".scratch-{}-{}",
        util::unix_millis_now(),
        sanitize_zip_name(&identifier)
    ));
    util::ensure_dir(&scratch_dir)?;

    let env = Arc::new(BuildEnvironment::current(dev, false, react_compiler));
    let plan = Plan {
        metadata: metadata.clone(),
        source_dir: input_dir.to_path_buf(),
        output_dir: scratch_dir.clone(),
        env,
    };
    let builder = Builder::new(plan)?;
    let outcome: BuilderOutcome = builder
        .run()
        .map_err(|e| Error::Release(format!("build {identifier}: {e:#}")))?;
    metadata.validate_entries(&scratch_dir)?;
    tracing::info!(?outcome, identifier, "built module");

    let out_metadata_path = scratch_dir.join("metadata.json");
    let out_metadata_json = serde_json::to_string(&metadata_value)
        .map_err(|e| Error::Release(format!("serialize metadata: {e}")))?;
    util::write_text(&out_metadata_path, &out_metadata_json)?;

    let zip_name = format!(
        "{}.zip",
        sanitize_zip_name(&format!("{identifier}@{full_version}"))
    );
    let zip_path = output_root.join(&zip_name);
    zip_directory(&scratch_dir, &zip_path)?;

    if let Err(error) = fs::remove_dir_all(&scratch_dir) {
        tracing::warn!(error = %error, path = %scratch_dir.display(), "failed to clean release scratch directory");
    }

    let checksum = sha256_file(&zip_path)?;

    Ok(ArtifactEntry {
        id: identifier,
        version: full_version,
        zip: zip_name,
        checksum,
        metadata: metadata_value,
    })
}

fn sha256_file(path: &Path) -> Result<String> {
    let bytes = fs::read(path).map_err(|source| Error::io(path, source))?;
    let mut hasher = Sha256::new();
    hasher.update(&bytes);
    Ok(hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect())
}

fn write_vault(
    output_root: &Path,
    artifacts: &[ArtifactEntry],
    base: &str,
    recommended: &[String],
    catalog: Option<&Path>,
) -> Result<PathBuf> {
    let target = catalog.map_or_else(|| output_root.join("vault.json"), Path::to_path_buf);
    let existing = if target.exists() {
        Some(util::read_json_value(&target)?)
    } else {
        None
    };
    let value = merge_vault(existing, artifacts, base, recommended)?;
    let contents = serde_json::to_string_pretty(&value)
        .map_err(|error| Error::Release(format!("serialize vault: {error}")))?;
    util::write_text(&target, &contents)?;
    Ok(target)
}

fn merge_vault(
    existing: Option<serde_json::Value>,
    artifacts: &[ArtifactEntry],
    base: &str,
    recommended: &[String],
) -> Result<serde_json::Value> {
    let mut root = existing.unwrap_or_else(|| serde_json::json!({ "modules": {} }));
    let root_object = root
        .as_object_mut()
        .ok_or_else(|| Error::Release("existing vault must be a JSON object".into()))?;

    {
        let modules = root_object
            .entry("modules")
            .or_insert_with(|| serde_json::json!({}))
            .as_object_mut()
            .ok_or_else(|| Error::Release("existing vault.modules must be a JSON object".into()))?;
        merge_artifacts(modules, artifacts, base)?;
    }

    let modules = root_object
        .get("modules")
        .and_then(serde_json::Value::as_object)
        .ok_or_else(|| Error::Release("vault.modules must be a JSON object".into()))?;

    let mut recommended_values: Vec<String> = root_object
        .get("recommended")
        .and_then(serde_json::Value::as_array)
        .map(|entries| {
            entries
                .iter()
                .filter_map(serde_json::Value::as_str)
                .filter(|identifier| modules.contains_key(*identifier))
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();

    for identifier in recommended {
        if modules.contains_key(identifier) && !recommended_values.contains(identifier) {
            recommended_values.push(identifier.clone());
        }
    }

    if recommended_values.is_empty() {
        root_object.remove("recommended");
    } else {
        root_object.insert("recommended".into(), serde_json::json!(recommended_values));
    }

    Ok(root)
}

fn merge_artifacts(
    modules: &mut serde_json::Map<String, serde_json::Value>,
    artifacts: &[ArtifactEntry],
    base: &str,
) -> Result<()> {
    let identifiers: Vec<String> = modules.keys().cloned().collect();
    for identifier in identifiers {
        let Some(module) = modules.get_mut(&identifier) else {
            continue;
        };
        let Some(versions) = module
            .get_mut("v")
            .and_then(serde_json::Value::as_object_mut)
        else {
            modules.remove(&identifier);
            continue;
        };
        versions.retain(|_, record| valid_catalog_record(record));
        for record in versions.values_mut() {
            if let Some(record) = record.as_object_mut() {
                record.remove("installed");
            }
        }
        if versions.is_empty() {
            modules.remove(&identifier);
        }
    }

    let base = base.trim_end_matches('/');
    for artifact in artifacts {
        let entry = serde_json::json!({
            "artifacts": [format!("{base}/{}", artifact.zip)],
            "checksum": artifact.checksum,
            "dependencies": artifact
                .metadata
                .get("dependencies")
                .cloned()
                .unwrap_or_else(|| serde_json::json!({})),
        });

        let module = modules
            .entry(artifact.id.clone())
            .or_insert_with(|| serde_json::json!({ "v": {} }));
        let versions = module
            .get_mut("v")
            .and_then(serde_json::Value::as_object_mut)
            .ok_or_else(|| {
                Error::Release(format!(
                    "catalog entry '{}' has a malformed versions map",
                    artifact.id
                ))
            })?;

        match versions.get(&artifact.version) {
            Some(existing) => {
                let checksum = existing.get("checksum").and_then(serde_json::Value::as_str);
                if checksum != Some(artifact.checksum.as_str()) {
                    return Err(Error::Release(format!(
                        "catalog already contains '{}@{}' with a different checksum; published versions are append-only",
                        artifact.id, artifact.version
                    )));
                }
            }
            None => {
                versions.insert(artifact.version.clone(), entry);
            }
        }
    }

    Ok(())
}

fn valid_catalog_record(record: &serde_json::Value) -> bool {
    let valid_checksum = record
        .get("checksum")
        .and_then(serde_json::Value::as_str)
        .is_some_and(|checksum| !checksum.is_empty());
    let valid_artifacts = record
        .get("artifacts")
        .and_then(serde_json::Value::as_array)
        .is_some_and(|artifacts| {
            !artifacts.is_empty()
                && artifacts
                    .iter()
                    .all(|artifact| artifact.as_str().is_some_and(|url| !url.is_empty()))
        });
    valid_checksum && valid_artifacts
}
fn sanitize_zip_name(name: &str) -> String {
    name.chars()
        .map(|c| {
            if c == '/' || c == '\\' || c == ' ' {
                '_'
            } else {
                c
            }
        })
        .collect()
}

fn zip_directory(src: &Path, dest: &Path) -> Result<()> {
    let file = File::create(dest).map_err(|source| Error::io(dest, source))?;
    let mut zip = ZipWriter::new(file);
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

    for entry in WalkDir::new(src).min_depth(1) {
        let entry = entry.map_err(|source| Error::io(src, source.into()))?;
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let name = path
            .strip_prefix(src)
            .map_err(|e| Error::Zip(e.to_string()))?
            .to_string_lossy()
            .into_owned();
        zip.start_file(name, options)
            .map_err(|e| Error::Zip(e.to_string()))?;
        let mut f = File::open(path).map_err(|source| Error::io(path, source))?;
        io::copy(&mut f, &mut zip).map_err(|source| Error::io(path, source))?;
    }

    zip.finish().map_err(|e| Error::Zip(e.to_string()))?;
    Ok(())
}
