//! Steam runtime discovery (`SteamLinuxRuntime_sniper`) and prefix dependency auto-sync.

use std::collections::BTreeSet;
use std::env;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::Command;

use rigg_core::SteamCompatPlan;

use crate::EngineError;
use crate::deps::{WinetricksRuntime, install_winetricks_deps, write_atomic};
use crate::exec::status_to_code;

/// Marker file inside `STEAM_COMPAT_DATA_PATH` recording winetricks verbs already installed by `rigg`.
const DEPS_MARKER_FILE: &str = ".rigg-deps";

/// Locates `SteamLinuxRuntime_sniper/run` across Steam roots and `libraryfolders.vdf`.
///
/// Returns `None` if already inside a `pressure-vessel` container.
pub fn discover_sniper_run() -> Option<String> {
    if env::var_os("PRESSURE_VESSEL_RUNTIME").is_some() {
        return None;
    }

    if let Some(explicit) = env::var_os("RIGG_SNIPER_RUN").filter(|v| !v.is_empty()) {
        let path = PathBuf::from(explicit);
        return if path.is_file() {
            path.to_str().map(ToOwned::to_owned)
        } else {
            None
        };
    }

    for lib in discover_steam_libraries() {
        let candidate = lib
            .join("steamapps")
            .join("common")
            .join("SteamLinuxRuntime_sniper")
            .join("run");
        if candidate.is_file() {
            return candidate.to_str().map(ToOwned::to_owned);
        }
    }

    None
}

/// Locates `<SteamLibrary>/steamapps/compatdata/<steam_app_id>/pfx` for a Steam game.
#[must_use]
pub fn discover_steam_compatdata_prefix(steam_app_id: u64) -> Option<String> {
    if let Some(compat_data) = env::var_os("STEAM_COMPAT_DATA_PATH").filter(|v| !v.is_empty()) {
        let pfx = PathBuf::from(compat_data).join("pfx");
        if pfx.is_dir() {
            return pfx.to_str().map(ToOwned::to_owned);
        }
    }

    let app_dir = steam_app_id.to_string();
    for lib in discover_steam_libraries() {
        let pfx = lib
            .join("steamapps")
            .join("compatdata")
            .join(&app_dir)
            .join("pfx");
        if pfx.is_dir() {
            return pfx.to_str().map(ToOwned::to_owned);
        }
    }
    None
}

fn discover_steam_libraries() -> Vec<PathBuf> {
    let mut steam_roots = Vec::new();
    if let Some(client_root) =
        env::var_os("STEAM_COMPAT_CLIENT_INSTALL_PATH").filter(|v| !v.is_empty())
    {
        steam_roots.push(PathBuf::from(client_root));
    }
    if let Some(data_dir) = dirs::data_local_dir() {
        steam_roots.push(data_dir.join("Steam"));
    }
    if let Some(home) = dirs::home_dir() {
        steam_roots.push(home.join(".steam").join("root"));
    }

    let mut libraries = Vec::new();
    for root in steam_roots {
        libraries.push(root.clone());
        let vdf_path = root.join("steamapps").join("libraryfolders.vdf");
        if let Ok(contents) = fs::read_to_string(&vdf_path) {
            for lib_path in parse_library_folders(&contents) {
                libraries.push(PathBuf::from(lib_path));
            }
        }
    }
    libraries
}

/// Initializes a Steam Proton prefix if needed, then installs any `plan.launch.deps` verbs
/// not yet recorded in `<compat_data_path>/.rigg-deps`.
///
/// Returns the list of newly installed verbs (empty when already up to date).
///
/// # Errors
///
/// Returns [`EngineError`] if prefix init, `winetricks`, or marker file I/O fails.
pub fn sync_missing_prefix_deps(
    winetricks_bin: &str,
    compat_data_path: &Path,
    plan: &SteamCompatPlan,
) -> Result<Vec<String>, EngineError> {
    if plan.launch.deps.is_empty() {
        return Ok(Vec::new());
    }

    let marker_path = compat_data_path.join(DEPS_MARKER_FILE);
    let marker_text = match fs::read_to_string(&marker_path) {
        Ok(text) => text,
        Err(err) if err.kind() == ErrorKind::NotFound => String::new(),
        Err(source) => {
            return Err(EngineError::ReadConfig {
                path: marker_path,
                source,
            });
        }
    };

    let mut installed: BTreeSet<String> = marker_text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(ToOwned::to_owned)
        .collect();

    let missing: Vec<String> = plan
        .launch
        .deps
        .iter()
        .filter(|verb| !installed.contains(verb.as_str()))
        .cloned()
        .collect();

    if missing.is_empty() {
        return Ok(Vec::new());
    }

    ensure_proton_prefix_initialized(compat_data_path, plan)?;

    let runtime = WinetricksRuntime::ProtonSniper {
        sniper_run_bin: plan.sniper_run_bin.clone(),
        runner_path: plan.runner_path.clone(),
        winetricks_bin: winetricks_bin.to_owned(),
    };

    let code = install_winetricks_deps(&runtime, &plan.launch, &missing)?;
    if code != 0 {
        return Err(EngineError::ToolFailed {
            tool: winetricks_bin.to_owned(),
            detail: format!("exited with code {code}"),
        });
    }

    for verb in &missing {
        installed.insert(verb.clone());
    }

    let mut contents: Vec<String> = installed.into_iter().collect();
    contents.push(String::new());
    write_atomic(&marker_path, contents.join("\n").as_bytes())?;

    Ok(missing)
}

/// Initializes a Steam Proton prefix (`pfx/` + `version`) if it does not exist yet.
///
/// # Errors
///
/// Returns [`EngineError`] if spawning Proton fails or exits non-zero.
pub fn ensure_proton_prefix_initialized(
    compat_data_path: &Path,
    plan: &SteamCompatPlan,
) -> Result<(), EngineError> {
    let pfx_dir = compat_data_path.join("pfx");
    let version_file = compat_data_path.join("version");
    if pfx_dir.is_dir() && version_file.is_file() {
        return Ok(());
    }

    let proton_bin = format!("{}/proton", plan.runner_path.trim_end_matches('/'));
    let (program, mut cmd) = if let Some(sniper) = &plan.sniper_run_bin {
        let mut c = Command::new(sniper);
        c.args(["--", &proton_bin, "runinprefix", "cmd", "/c", "exit"]);
        (sniper.clone(), c)
    } else {
        let mut c = Command::new(&proton_bin);
        c.args(["runinprefix", "cmd", "/c", "exit"]);
        (proton_bin, c)
    };

    for key in &plan.launch.unset_env {
        cmd.env_remove(key);
    }
    cmd.envs(&plan.launch.env);

    let status = cmd.status().map_err(|source| EngineError::SpawnFailed {
        program: program.clone(),
        source,
        post_hook_errors: Vec::new(),
    })?;
    if !status.success() {
        return Err(EngineError::ToolFailed {
            tool: program,
            detail: format!("prefix init exited with code {}", status_to_code(status)),
        });
    }
    Ok(())
}

fn parse_library_folders(vdf: &str) -> Vec<String> {
    let mut paths = Vec::new();
    for line in vdf.lines() {
        let trimmed = line.trim();
        let Some(rest) = trimmed.strip_prefix("\"path\"") else {
            continue;
        };
        let rest = rest.trim();
        if let Some(stripped) = rest.strip_prefix('"').and_then(|s| s.strip_suffix('"'))
            && !stripped.is_empty()
        {
            paths.push(stripped.replace("\\\\", "\\"));
        }
    }
    paths
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_paths_from_libraryfolders_vdf() {
        let vdf = r#"
        "libraryfolders"
        {
            "0"
            {
                "path"		"/home/user/.local/share/Steam"
            }
            "1"
            {
                "path"		"/var/games/SteamLibrary"
            }
        }
        "#;
        assert_eq!(
            parse_library_folders(vdf),
            vec!["/home/user/.local/share/Steam", "/var/games/SteamLibrary"]
        );
    }
}
