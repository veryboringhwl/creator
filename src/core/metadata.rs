use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};
use std::str::FromStr;
use std::sync::LazyLock;

use regex::Regex;
use serde::{Deserialize, Serialize};

use crate::core::{Error, Result};

static MODULE_NAME_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^[a-z0-9][a-z0-9-]*$").expect("module name regex is a compile-time constant")
});

#[derive(Clone, Debug, Eq, Hash, Ord, PartialOrd, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct ModuleIdentifier(String);

impl ModuleIdentifier {
    pub fn new(s: impl Into<String>) -> Result<Self> {
        let s = s.into();
        if s.is_empty() || s.chars().any(char::is_whitespace) {
            return Err(Error::InvalidIdentifier(s));
        }
        Ok(Self(s))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for ModuleIdentifier {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl TryFrom<String> for ModuleIdentifier {
    type Error = Error;

    fn try_from(value: String) -> Result<Self> {
        Self::new(value)
    }
}

impl From<ModuleIdentifier> for String {
    fn from(id: ModuleIdentifier) -> Self {
        id.0
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct MetadataEntries {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub js: Option<String>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub css: Option<String>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub patches: Option<String>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preload: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum LifecycleAdvice {
    NotNeeded,
    ReloadSuggested,
    ReloadNeeded,
    RestartNeeded,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Metadata {
    #[serde(rename = "$schema", default, skip_serializing_if = "Option::is_none")]
    pub schema: Option<String>,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preview: Option<String>,
    pub version: String,
    pub authors: Vec<String>,
    #[serde(default)]
    pub description: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub readme: Option<String>,
    #[serde(default)]
    pub entries: MetadataEntries,
    #[serde(default)]
    pub dependencies: BTreeMap<ModuleIdentifier, semver::VersionReq>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lifecycle_advice: Option<LifecycleAdvice>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub has_vault: Option<bool>,
}

impl Metadata {
    pub fn has_js(&self) -> bool {
        self.entries.js.is_some()
    }

    pub fn has_css(&self) -> bool {
        self.entries.css.is_some()
    }

    pub fn module_root_from(&self, metadata_path: &std::path::Path) -> Option<PathBuf> {
        metadata_path.parent().map(|p| p.to_path_buf())
    }

    pub fn parse_version(&self) -> Option<semver::Version> {
        semver::Version::from_str(&self.version).ok()
    }

    pub fn validate(&self, module_dir: &Path) -> Result<()> {
        if !MODULE_NAME_RE.is_match(&self.name) {
            return Err(Error::metadata(
                module_dir,
                format!("name '{}' must match ^[a-z0-9][a-z0-9-]*$", self.name),
            ));
        }

        if let Some(display_name) = &self.display_name
            && display_name.trim().is_empty()
        {
            return Err(Error::metadata(module_dir, "displayName must not be empty"));
        }

        let dir_name = module_dir
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or_else(|| Error::metadata(module_dir, "module directory has no name"))?;
        if dir_name != self.name {
            return Err(Error::metadata(
                module_dir,
                format!(
                    "name '{}' must match the module directory '{}'",
                    self.name, dir_name
                ),
            ));
        }

        if let Some(preview) = &self.preview {
            require_relative_file(module_dir, preview, "preview")?;
        }
        if let Some(readme) = &self.readme {
            require_relative_file(module_dir, readme, "readme")?;
        }

        if !self
            .dependencies
            .keys()
            .any(|key| key.as_str() == "Spotify")
        {
            return Err(Error::metadata(
                module_dir,
                "dependencies.Spotify is required; declare the Spotify versions this module supports",
            ));
        }

        Ok(())
    }

    pub fn validate_entries(&self, output_dir: &Path) -> Result<()> {
        for (label, entry) in [
            ("entries.js", self.entries.js.as_deref()),
            ("entries.css", self.entries.css.as_deref()),
            ("entries.patches", self.entries.patches.as_deref()),
            ("entries.preload", self.entries.preload.as_deref()),
        ] {
            if let Some(entry) = entry {
                require_relative_file(output_dir, entry, label)?;
            }
        }
        Ok(())
    }
}

fn require_relative_file(base: &Path, relative: &str, label: &str) -> Result<()> {
    let path = Path::new(relative);
    if path.is_absolute() {
        return Err(Error::metadata(
            base,
            format!("{label} path '{relative}' must be relative and stay inside the module"),
        ));
    }

    let mut normalized = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::Normal(part) => normalized.push(part),
            Component::Prefix(_) | Component::RootDir | Component::ParentDir => {
                return Err(Error::metadata(
                    base,
                    format!(
                        "{label} path '{relative}' must be relative and stay inside the module"
                    ),
                ));
            }
        }
    }

    if !exists_exact(base, &normalized) {
        return Err(Error::metadata(
            base,
            format!("{label} path '{relative}' does not exist with the exact case"),
        ));
    }

    Ok(())
}

fn exists_exact(base: &Path, relative: &Path) -> bool {
    let mut current = base.to_path_buf();
    for component in relative.components() {
        let Component::Normal(name) = component else {
            return false;
        };
        let Ok(entries) = std::fs::read_dir(&current) else {
            return false;
        };
        let Some(entry) = entries
            .filter_map(std::io::Result::ok)
            .find(|entry| entry.file_name() == name)
        else {
            return false;
        };
        current = entry.path();
    }
    current.is_file()
}
