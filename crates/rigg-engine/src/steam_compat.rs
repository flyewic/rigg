//! Steam runtime discovery (`SteamLinuxRuntime_sniper`) and prefix dependency auto-sync.

use std::collections::BTreeSet;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use rigg_core::LaunchPlan;

use crate::EngineError;
use crate::deps::install_winetricks_deps;

/// Marker file inside `STEAM_COMPAT_DATA_PATH` recording winetricks verbs already installed by `rigg`.
const DEPS_MARKER_FILE: &str = ".rigg-deps";

/// Locates `SteamLinuxRuntime_sniper/run` in the Steam client installation, if present.
pub fn discover_sniper_run() -> Option<String> {
    if let Some(explicit) = env::var_os("RIGG_SNIPER_RUN") {
        let path = PathBuf::from(explicit);
        if path.is_file() {
            return Some(path.to_string_lossy().into_owned());
        }
    }

    let mut steam_roots = Vec::new();
    if let Some(client_root) = env::var_os("STEAM_COMPAT_CLIENT_INSTALL_PATH") {
        steam_roots.push(PathBuf::from(client_root));
    }
    if let Some(data_dir) = dirs::data_local_dir() {
        steam_roots.push(data_dir.join("Steam"));
    }
    if let Some(home) = dirs::home_dir() {
        steam_roots.push(home.join(".steam").join("root"));
    }

    for root in steam_roots {
        let candidate = root
            .join("steamapps")
            .join("common")
            .join("SteamLinuxRuntime_sniper")
            .join("run");
        if candidate.is_file() {
            return Some(candidate.to_string_lossy().into_owned());
        }
    }

    None
}

/// Installs any `plan.deps` verbs not yet recorded in `<compat_data_path>/.rigg-deps`.
///
/// Returns the list of newly installed verbs (empty when already up to date).
///
/// # Errors
///
/// Returns [`EngineError`] if `winetricks` fails or the marker file cannot be written.
pub fn sync_missing_prefix_deps(
    winetricks_bin: &str,
    compat_data_path: &Path,
    plan: &LaunchPlan,
) -> Result<Vec<String>, EngineError> {
    if plan.deps.is_empty() {
        return Ok(Vec::new());
    }

    let marker_path = compat_data_path.join(DEPS_MARKER_FILE);
    let mut installed: BTreeSet<String> = fs::read_to_string(&marker_path)
        .unwrap_or_default()
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(ToOwned::to_owned)
        .collect();

    let missing: Vec<String> = plan
        .deps
        .iter()
        .filter(|verb| !installed.contains(verb.as_str()))
        .cloned()
        .collect();

    if missing.is_empty() {
        return Ok(Vec::new());
    }

    let code = install_winetricks_deps(winetricks_bin, plan, &missing)?;
    if code != 0 {
        return Err(EngineError::ToolFailed {
            tool: winetricks_bin.to_owned(),
            detail: format!("exited with code {code}"),
        });
    }

    for verb in &missing {
        installed.insert(verb.clone());
    }

    if let Some(parent) = marker_path.parent() {
        fs::create_dir_all(parent).map_err(|source| EngineError::WriteConfig {
            path: marker_path.clone(),
            source,
        })?;
    }
    let mut contents: Vec<String> = installed.into_iter().collect();
    contents.push(String::new());
    fs::write(&marker_path, contents.join("\n")).map_err(|source| EngineError::WriteConfig {
        path: marker_path,
        source,
    })?;

    Ok(missing)
}
