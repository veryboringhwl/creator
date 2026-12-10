use std::fs;
use std::path::Path;

use serde::de::DeserializeOwned;

use crate::core::{Error, Result};

pub fn read_json<T: DeserializeOwned>(path: &Path) -> Result<T> {
    let contents = fs::read_to_string(path).map_err(|source| Error::io(path, source))?;
    serde_json::from_str(&contents).map_err(|e| Error::parse(path, format!("JSON: {e}")))
}

pub fn read_json_value(path: &Path) -> Result<serde_json::Value> {
    let contents = fs::read_to_string(path).map_err(|source| Error::io(path, source))?;
    serde_json::from_str(&contents).map_err(|e| Error::parse(path, format!("JSON: {e}")))
}

pub fn write_text(path: &Path, contents: &str) -> Result<()> {
    write_bytes(path, contents.as_bytes())
}

pub fn write_bytes(path: &Path, bytes: &[u8]) -> Result<()> {
    if let Ok(existing) = fs::read(path)
        && existing == bytes
    {
        return Ok(());
    }

    ensure_parent(path)?;
    fs::write(path, bytes).map_err(|source| Error::io(path, source))
}

pub fn ensure_parent(path: &Path) -> Result<()> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent).map_err(|source| Error::io(parent, source))?;
    }
    Ok(())
}

pub fn ensure_dir(path: &Path) -> Result<()> {
    fs::create_dir_all(path).map_err(|source| Error::io(path, source))
}

pub fn remove_if_exists(path: &Path) -> Result<()> {
    match fs::metadata(path) {
        Ok(_) => match fs::remove_file(path) {
            Ok(()) => Ok(()),
            Err(err) if err.kind() == std::io::ErrorKind::IsADirectory => {
                fs::remove_dir_all(path).map_err(|source| Error::io(path, source))
            }
            Err(err) => Err(Error::io(path, err)),
        },
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(err) => Err(Error::io(path, err)),
    }
}

pub fn normalize_slashes(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

pub fn path_key(path: &Path) -> String {
    let normalized = normalize_slashes(path);

    if cfg!(windows) {
        normalized.to_lowercase()
    } else {
        normalized
    }
}

pub fn path_within(path: &Path, root: &Path) -> bool {
    let mut root_key = path_key(root);

    if !root_key.ends_with('/') {
        root_key.push('/');
    }

    path_key(path).starts_with(&root_key)
}

pub fn unix_millis_now() -> u128 {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

pub fn line_column(source: &str, offset: usize) -> (usize, usize) {
    let prefix = &source[..offset.min(source.len())];
    let line = 1 + prefix.bytes().filter(|byte| *byte == b'\n').count();
    let column = prefix
        .rsplit('\n')
        .next()
        .map_or(1, |text| text.chars().count() + 1);
    (line, column)
}
