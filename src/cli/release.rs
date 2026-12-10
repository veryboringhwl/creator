use std::path::PathBuf;

use crate::core::{Error, Result, util};
use crate::release::{self, ReleaseSpec};

#[derive(Debug, Clone)]
pub struct ReleaseOpts {
    pub inputs: Vec<PathBuf>,
    pub output_dir: PathBuf,
    pub catalog: Option<PathBuf>,
    pub dev: bool,
    pub react_compiler: bool,
    pub download_base_url: Option<String>,
    pub recommended: Vec<String>,
}

pub fn run(opts: ReleaseOpts) -> Result<()> {
    let manifest = release::run(ReleaseSpec {
        inputs: opts.inputs,
        output_dir: opts.output_dir.clone(),
        catalog: opts.catalog,
        dev: opts.dev,
        react_compiler: opts.react_compiler,
        download_base_url: opts.download_base_url,
        recommended: opts.recommended,
    })?;

    for entry in &manifest.artifacts {
        println!("  {}", entry.zip);
    }
    for entry in &manifest.failed {
        eprintln!("  FAILED {}: {}", entry.dir, entry.error);
    }
    let manifest_path = opts.output_dir.join("release-manifest.json");
    let manifest_json = serde_json::to_string_pretty(&manifest)
        .map_err(|e| Error::Scaffold(format!("serialize manifest: {e}")))?;
    util::write_text(&manifest_path, &manifest_json)?;

    println!(
        "\n{} artifacts, {} failed — manifest written to {}",
        manifest.artifacts.len(),
        manifest.failed.len(),
        manifest_path.display()
    );

    if let Some(vault) = &manifest.vault {
        println!("vault written to {vault}");
    }

    if !manifest.failed.is_empty() {
        return Err(Error::Release(format!(
            "{} module(s) failed",
            manifest.failed.len()
        )));
    }

    Ok(())
}
