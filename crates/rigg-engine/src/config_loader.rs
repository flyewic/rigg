//! Discovery and layered loading of Nix-generated JSON and local TOML configs.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use rigg_core::Config;

use crate::EngineError;

/// Default system-level NixOS config path.
pub const DEFAULT_SYSTEM_CONFIG: &str = "/etc/rigg/config.json";

/// Filesystem locations checked when loading layered `rigg` configuration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigPaths {
    /// System-wide NixOS-generated JSON config.
    pub system_nix: PathBuf,
    /// User-level Nix/hjem-generated JSON config.
    pub user_nix: Option<PathBuf>,
    /// User-editable local TOML overrides.
    pub user_overrides: Option<PathBuf>,
}

impl ConfigPaths {
    /// Discovers standard config paths from environment variables and XDG directories.
    pub fn discover() -> Self {
        let system_nix = env::var_os("RIGG_SYSTEM_CONFIG")
            .map_or_else(|| PathBuf::from(DEFAULT_SYSTEM_CONFIG), PathBuf::from);
        let config_dir = env::var_os("RIGG_CONFIG_DIR")
            .map(PathBuf::from)
            .or_else(|| dirs::config_dir().map(|dir| dir.join("rigg")));

        let user_nix = config_dir.as_ref().map(|dir| dir.join("nix.json"));
        let user_overrides = config_dir.as_ref().map(|dir| dir.join("overrides.toml"));

        Self {
            system_nix,
            user_nix,
            user_overrides,
        }
    }
}

/// Merged configuration along with the ordered list of files that existed on disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadedConfig {
    /// Final merged configuration.
    pub config: Config,
    /// Config files loaded, in precedence order (lowest to highest).
    pub loaded_files: Vec<PathBuf>,
}

/// Returns the default base directory for `WINEPREFIX` paths (`$XDG_DATA_HOME/rigg/prefixes`).
pub fn default_prefix_dir() -> Option<String> {
    let dir = env::var_os("RIGG_PREFIX_DIR")
        .map(PathBuf::from)
        .or_else(|| dirs::data_local_dir().map(|d| d.join("rigg").join("prefixes")))?;
    Some(dir.to_string_lossy().into_owned())
}

/// Loads and merges all existing layers from `paths`.
///
/// Missing files are silently skipped so `rigg` works with zero config.
///
/// # Errors
///
/// Returns [`EngineError`] if an existing config file cannot be read or parsed.
pub fn load_config(paths: &ConfigPaths) -> Result<LoadedConfig, EngineError> {
    let mut merged = Config::default();
    let mut loaded_files = Vec::new();

    let candidates = [
        Some(paths.system_nix.as_path()),
        paths.user_nix.as_deref(),
        paths.user_overrides.as_deref(),
    ];

    for path in candidates.into_iter().flatten() {
        if !path.exists() {
            continue;
        }
        let layer = load_file(path)?;
        merged = merged.merge(&layer);
        loaded_files.push(path.to_path_buf());
    }

    Ok(LoadedConfig {
        config: merged,
        loaded_files,
    })
}

/// Loads a single JSON or TOML configuration file based on its extension.
///
/// Files ending in `.toml` are parsed as TOML; all other extensions are parsed as JSON.
///
/// # Errors
///
/// Returns [`EngineError`] if the file cannot be read or parsed.
pub fn load_file(path: &Path) -> Result<Config, EngineError> {
    let contents = fs::read_to_string(path).map_err(|source| EngineError::ReadConfig {
        path: path.to_path_buf(),
        source,
    })?;

    let is_toml = path
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("toml"));

    let parsed = if is_toml {
        Config::from_toml(&contents)
    } else {
        Config::from_json(&contents)
    };

    parsed.map_err(|source| EngineError::ParseConfig {
        path: path.to_path_buf(),
        source,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loads_and_merges_existing_layers() {
        let dir = tempfile::tempdir().unwrap();
        let sys = dir.path().join("system.json");
        let user_nix = dir.path().join("nix.json");
        let overrides = dir.path().join("overrides.toml");

        fs::write(
            &sys,
            r#"{
              "version": 1,
              "default_profiles": ["base"],
              "profiles": { "base": { "gamemode": true } }
            }"#,
        )
        .unwrap();

        fs::write(
            &overrides,
            r"
            [profiles.base]
            mangohud = true
            ",
        )
        .unwrap();

        let paths = ConfigPaths {
            system_nix: sys.clone(),
            user_nix: Some(user_nix),
            user_overrides: Some(overrides.clone()),
        };

        let loaded = load_config(&paths).unwrap();
        assert_eq!(loaded.loaded_files, vec![sys, overrides]);
        let base = loaded.config.profiles.get("base").unwrap();
        assert_eq!(base.gamemode, Some(true));
        assert_eq!(base.mangohud, Some(true));
    }
}
