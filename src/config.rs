use std::{
    fs,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result};
use serde::Deserialize;

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub log_batch_size: usize,
}

impl Default for Config {
    fn default() -> Self {
        Self { log_batch_size: 5 }
    }
}

// read `$HOME/.config/dockerlogs/config.json`; a missing file gives the defaults.
pub fn load() -> Result<Config> {
    match config_path() {
        Some(path) => load_from(&path),
        None => Ok(Config::default()),
    }
}

fn config_path() -> Option<PathBuf> {
    let home = std::env::var_os("HOME")?;
    Some(PathBuf::from(home).join(".config/dockerlogs/config.json"))
}

fn load_from(path: &Path) -> Result<Config> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Config::default()),
        Err(e) => return Err(e).with_context(|| format!("failed to read {}", path.display())),
    };
    serde_json::from_str(&text).with_context(|| format!("invalid config in {}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(name: &str, text: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("lazydlogs-config-{}-{name}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.json");
        fs::write(&path, text).unwrap();
        path
    }

    #[test]
    fn missing_file_gives_defaults() {
        let path = std::env::temp_dir().join("lazydlogs-config-does-not-exist/config.json");
        assert_eq!(load_from(&path).unwrap(), Config::default());
    }

    #[test]
    fn reads_values_from_file() {
        let path = write("values", r#"{"log_batch_size": 20}"#);
        assert_eq!(load_from(&path).unwrap(), Config { log_batch_size: 20 });
    }

    #[test]
    fn missing_fields_keep_defaults() {
        let path = write("empty", "{}");
        assert_eq!(load_from(&path).unwrap(), Config::default());
    }

    #[test]
    fn unknown_field_is_an_error_naming_the_file() {
        let path = write("unknown", r#"{"batch": 20}"#);
        let error = format!("{:#}", load_from(&path).unwrap_err());
        assert!(error.contains(&path.display().to_string()), "{error}");
        assert!(error.contains("unknown field"), "{error}");
    }
}
