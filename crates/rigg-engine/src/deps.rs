//! Interactive `fzf` dependency picker, atomic `overrides.toml` updates, and Proton-aware `winetricks`.

use std::env;
use std::fs;
use std::io::{ErrorKind, Write as _};
use std::path::Path;
use std::process::{Command, ExitStatus, Stdio};

use rigg_core::{
    CURATED_DEPS, LaunchPlan, add_game_deps_toml, format_fzf_line, parse_fzf_verb,
    remove_game_deps_toml,
};

use crate::EngineError;
use crate::exec::status_to_code;

/// Operation to perform on `[games.<game>].deps` in `overrides.toml`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DepsMutation {
    /// Add verbs to the game's `deps` list.
    Add,
    /// Remove verbs from the game's `deps` list.
    Remove,
}

/// Runtime strategy used to execute `winetricks` against a game's prefix.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WinetricksRuntime {
    /// Run `umu-run winetricks -q <verbs...>` inside Proton's pressure-vessel container.
    Umu {
        /// Path to `umu-run`.
        umu_run_bin: String,
    },
    /// Run `winetricks` inside Steam's Sniper runtime with `WINE`/`WINESERVER`/`PATH` pointing at Proton.
    ProtonSniper {
        /// Optional path to `SteamLinuxRuntime_sniper/run`.
        sniper_run_bin: Option<String>,
        /// Path to the Proton runner directory.
        runner_path: String,
        /// Path to `winetricks`.
        winetricks_bin: String,
    },
    /// Run plain `winetricks -q <verbs...>` directly (non-Proton Wine prefix).
    Plain {
        /// Path to `winetricks`.
        winetricks_bin: String,
    },
}

/// Opens `fzf` to pick a game name from `games`.
///
/// Returns `Ok(None)` if the user cancelled (`Esc` / `Ctrl-C`).
///
/// # Errors
///
/// Returns [`EngineError::ToolFailed`] if `fzf` cannot be spawned or fails unexpectedly.
pub fn pick_game_with_fzf(fzf_bin: &str, games: &[String]) -> Result<Option<String>, EngineError> {
    let input = games.join("\n");
    let lines = run_fzf(
        fzf_bin,
        &[
            "--prompt=game> ",
            "--header=Select a game (Enter: select, Esc: cancel)",
        ],
        &input,
    )?;
    Ok(lines.into_iter().next())
}

/// Opens `fzf --multi` over the curated winetricks catalog (marking already-configured deps).
///
/// Returns the list of selected verb names (empty if cancelled).
///
/// # Errors
///
/// Returns [`EngineError::ToolFailed`] if `fzf` cannot be spawned or fails unexpectedly.
pub fn pick_deps_with_fzf(
    fzf_bin: &str,
    game: &str,
    existing_deps: &[String],
) -> Result<Vec<String>, EngineError> {
    let mut lines = Vec::with_capacity(CURATED_DEPS.len());
    for entry in CURATED_DEPS {
        let marker = if existing_deps.iter().any(|dep| dep == entry.verb) {
            " *"
        } else {
            ""
        };
        lines.push(format_fzf_line(entry, marker));
    }

    let prompt = format!("--prompt=deps ({game})> ");
    let selected = run_fzf(
        fzf_bin,
        &[
            "--multi",
            &prompt,
            "--header=Tab: toggle  Enter: add  Esc: cancel  (* = already added)",
            "--delimiter=\t",
            "--with-nth=1,2,3",
        ],
        &lines.join("\n"),
    )?;

    Ok(selected
        .iter()
        .filter_map(|line| parse_fzf_verb(line).map(ToOwned::to_owned))
        .collect())
}

/// Updates `[games.<game>].deps` inside `overrides_path` losslessly and atomically.
///
/// Returns the verbs that were actually added or removed.
///
/// # Errors
///
/// Returns [`EngineError`] if the file cannot be read, parsed, or written.
pub fn mutate_overrides_deps(
    overrides_path: &Path,
    game: &str,
    verbs: &[String],
    mutation: DepsMutation,
) -> Result<Vec<String>, EngineError> {
    let existing = match fs::read_to_string(overrides_path) {
        Ok(contents) => contents,
        Err(err) if err.kind() == ErrorKind::NotFound => String::new(),
        Err(source) => {
            return Err(EngineError::ReadConfig {
                path: overrides_path.to_path_buf(),
                source,
            });
        }
    };

    let (updated, changed) = match mutation {
        DepsMutation::Add => add_game_deps_toml(&existing, game, verbs),
        DepsMutation::Remove => remove_game_deps_toml(&existing, game, verbs),
    }
    .map_err(|source| EngineError::EditOverrides {
        path: overrides_path.to_path_buf(),
        source,
    })?;

    if !changed.is_empty() {
        write_atomic(overrides_path, updated.as_bytes())?;
    }

    Ok(changed)
}

/// Runs `winetricks -q <verbs...>` using the appropriate runtime for `plan`'s prefix.
///
/// Refuses to run if `WINEPREFIX` is not set in `plan.env` to prevent polluting `~/.wine`.
///
/// # Errors
///
/// Returns [`EngineError::MissingWinePrefix`] or [`EngineError::SpawnFailed`].
pub fn install_winetricks_deps(
    runtime: &WinetricksRuntime,
    plan: &LaunchPlan,
    verbs: &[String],
) -> Result<i32, EngineError> {
    if verbs.is_empty() {
        return Ok(0);
    }
    if !plan.env.contains_key("WINEPREFIX") {
        return Err(EngineError::MissingWinePrefix);
    }

    let (program, mut cmd) = match runtime {
        WinetricksRuntime::Umu { umu_run_bin } => {
            let mut c = Command::new(umu_run_bin);
            c.arg("winetricks").arg("-q").args(verbs);
            (umu_run_bin.clone(), c)
        }
        WinetricksRuntime::ProtonSniper {
            sniper_run_bin,
            runner_path,
            winetricks_bin,
        } => {
            let proton_bin_dir = format!("{}/files/bin", runner_path.trim_end_matches('/'));
            let (prog, mut c) = if let Some(sniper) = sniper_run_bin {
                let mut c = Command::new(sniper);
                c.arg("--").arg(winetricks_bin).arg("-q").args(verbs);
                (sniper.clone(), c)
            } else {
                let mut c = Command::new(winetricks_bin);
                c.arg("-q").args(verbs);
                (winetricks_bin.clone(), c)
            };
            let wine_path = format!("{proton_bin_dir}/wine");
            let wineserver_path = format!("{proton_bin_dir}/wineserver");
            c.env("WINE", wine_path);
            c.env("WINESERVER", wineserver_path);
            let existing_path = env::var("PATH").unwrap_or_default();
            if existing_path.is_empty() {
                c.env("PATH", proton_bin_dir);
            } else {
                c.env("PATH", format!("{proton_bin_dir}:{existing_path}"));
            }
            (prog, c)
        }
        WinetricksRuntime::Plain { winetricks_bin } => {
            let mut c = Command::new(winetricks_bin);
            c.arg("-q").args(verbs);
            (winetricks_bin.clone(), c)
        }
    };

    for key in &plan.unset_env {
        cmd.env_remove(key);
    }
    cmd.envs(&plan.env);

    let status = cmd.status().map_err(|source| EngineError::SpawnFailed {
        program,
        source,
        post_hook_errors: Vec::new(),
    })?;
    Ok(status_to_code(status))
}

/// Atomically writes `bytes` to `path` via a sibling temporary file and `rename`.
///
/// # Errors
///
/// Returns [`EngineError::WriteConfig`] if directory creation, write, sync, or rename fails.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), EngineError> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent).map_err(|source| EngineError::WriteConfig {
            path: path.to_path_buf(),
            source,
        })?;
    }

    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("rigg-file");
    let tmp_path = path.with_file_name(format!(".{file_name}.tmp.{}", std::process::id()));

    let write_res = (|| -> std::io::Result<()> {
        let mut file = fs::File::create(&tmp_path)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        fs::rename(&tmp_path, path)?;
        Ok(())
    })();

    if let Err(source) = write_res {
        drop(fs::remove_file(&tmp_path));
        return Err(EngineError::WriteConfig {
            path: path.to_path_buf(),
            source,
        });
    }
    Ok(())
}

fn run_fzf(fzf_bin: &str, args: &[&str], input: &str) -> Result<Vec<String>, EngineError> {
    let mut child = Command::new(fzf_bin)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|source| EngineError::SpawnFailed {
            program: fzf_bin.to_owned(),
            source,
            post_hook_errors: Vec::new(),
        })?;

    if let Some(mut stdin) = child.stdin.take()
        && let Err(err) = stdin.write_all(input.as_bytes())
        && err.kind() != ErrorKind::BrokenPipe
    {
        drop(stdin);
        drop(child.kill());
        drop(child.wait());
        return Err(EngineError::ToolFailed {
            tool: fzf_bin.to_owned(),
            detail: err.to_string(),
        });
    }

    let output = child
        .wait_with_output()
        .map_err(|source| EngineError::ToolFailed {
            tool: fzf_bin.to_owned(),
            detail: source.to_string(),
        })?;

    // fzf exits 1 (no match) or 130 (Esc / Ctrl-C) when cancelled.
    if matches!(output.status.code(), Some(1 | 130)) {
        return Ok(Vec::new());
    }
    if !output.status.success() {
        return Err(EngineError::ToolFailed {
            tool: fzf_bin.to_owned(),
            detail: format_exit_detail(output.status, &output.stderr),
        });
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    Ok(stdout
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(ToOwned::to_owned)
        .collect())
}

fn format_exit_detail(status: ExitStatus, stderr: &[u8]) -> String {
    let text = String::from_utf8_lossy(stderr).trim().to_owned();
    if text.is_empty() {
        format!("exited with code {}", status_to_code(status))
    } else {
        text
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    #[test]
    fn mutates_overrides_file_atomically_on_disk() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("rigg").join("overrides.toml");

        let added = mutate_overrides_deps(
            &path,
            "cyberpunk",
            &["vcrun2022".into(), "corefonts".into()],
            DepsMutation::Add,
        )
        .unwrap();
        assert_eq!(added, vec!["vcrun2022", "corefonts"]);

        let content = fs::read_to_string(&path).unwrap();
        assert!(content.contains("vcrun2022"));
        assert!(content.contains("corefonts"));

        let removed = mutate_overrides_deps(
            &path,
            "cyberpunk",
            &["corefonts".into()],
            DepsMutation::Remove,
        )
        .unwrap();
        assert_eq!(removed, vec!["corefonts"]);
    }

    #[test]
    fn refuses_winetricks_when_wineprefix_is_missing() {
        let plan = LaunchPlan {
            program: "sh".into(),
            args: Vec::new(),
            working_dir: None,
            env: BTreeMap::new(),
            unset_env: Vec::new(),
            pre_hooks: Vec::new(),
            post_hooks: Vec::new(),
            deps: vec!["vcrun2022".into()],
            companions: Vec::new(),
            save_mounts: Vec::new(),
            save_backup: false,
            ludusavi_name: None,
            matched_game: Some("test".into()),
            scope_label: "test".into(),
            active_profiles: Vec::new(),
            provenance: Vec::new(),
        };
        let err = install_winetricks_deps(
            &WinetricksRuntime::Plain {
                winetricks_bin: "winetricks".into(),
            },
            &plan,
            &plan.deps,
        )
        .unwrap_err();
        assert!(matches!(err, EngineError::MissingWinePrefix));
    }
}
