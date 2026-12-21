//! Interactive `fzf` dependency picker, `overrides.toml` updates, and `winetricks` syncing.

use std::fs;
use std::io::Write as _;
use std::path::Path;
use std::process::{Command, Stdio};

use rigg_core::{
    CURATED_DEPS, LaunchPlan, add_game_deps_toml, format_fzf_line, parse_fzf_verb,
    remove_game_deps_toml,
};

use crate::EngineError;

/// Operation to perform on `[games.<game>].deps` in `overrides.toml`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DepsMutation {
    /// Add verbs to the game's `deps` list.
    Add,
    /// Remove verbs from the game's `deps` list.
    Remove,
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

/// Updates `[games.<game>].deps` inside `overrides_path` losslessly, creating the file if needed.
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
    let existing = if overrides_path.exists() {
        fs::read_to_string(overrides_path).map_err(|source| EngineError::ReadConfig {
            path: overrides_path.to_path_buf(),
            source,
        })?
    } else {
        String::new()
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
        if let Some(parent) = overrides_path.parent() {
            fs::create_dir_all(parent).map_err(|source| EngineError::WriteConfig {
                path: overrides_path.to_path_buf(),
                source,
            })?;
        }
        fs::write(overrides_path, updated).map_err(|source| EngineError::WriteConfig {
            path: overrides_path.to_path_buf(),
            source,
        })?;
    }

    Ok(changed)
}

/// Runs `winetricks -q <verbs...>` inside `plan`'s resolved game environment.
///
/// # Errors
///
/// Returns [`EngineError::SpawnFailed`] if `winetricks` cannot be spawned.
pub fn install_winetricks_deps(
    winetricks_bin: &str,
    plan: &LaunchPlan,
    verbs: &[String],
) -> Result<i32, EngineError> {
    if verbs.is_empty() {
        return Ok(0);
    }

    let mut cmd = Command::new(winetricks_bin);
    cmd.arg("-q").args(verbs);
    for key in &plan.unset_env {
        cmd.env_remove(key);
    }
    cmd.envs(&plan.env);

    let status = cmd.status().map_err(|source| EngineError::SpawnFailed {
        program: winetricks_bin.to_owned(),
        source,
    })?;
    Ok(status.code().unwrap_or(1))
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
        })?;

    if let Some(mut stdin) = child.stdin.take()
        && let Err(err) = stdin.write_all(input.as_bytes())
        && err.kind() != std::io::ErrorKind::BrokenPipe
    {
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
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(EngineError::ToolFailed {
            tool: fzf_bin.to_owned(),
            detail: stderr.trim().to_owned(),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mutates_overrides_file_on_disk() {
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
}
