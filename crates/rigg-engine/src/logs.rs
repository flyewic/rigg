//! Per-run log directory management, retention pruning, and log reading for `rigg logs`.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::EngineError;

/// Maximum number of log files retained per game before older logs are pruned.
const MAX_LOGS_PER_GAME: usize = 10;

/// Returns the base directory where `rigg` stores per-run game logs.
pub fn default_log_dir() -> Option<PathBuf> {
    if let Some(explicit) = env::var_os("RIGG_LOG_DIR").filter(|v| !v.is_empty()) {
        return Some(PathBuf::from(explicit));
    }
    dirs::state_dir()
        .or_else(dirs::data_local_dir)
        .map(|base| base.join("rigg").join("logs"))
}

/// Sanitizes a game name or executable basename into a safe directory slug.
#[must_use]
pub fn sanitize_log_slug(raw: &str) -> String {
    let base = raw.rsplit('/').next().unwrap_or(raw);
    let mut out = String::with_capacity(base.len());
    for ch in base.chars() {
        if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' {
            out.push(ch.to_ascii_lowercase());
        } else if !out.ends_with('-') {
            out.push('-');
        }
    }
    let trimmed = out.trim_matches('-');
    if trimmed.is_empty() {
        "game".to_owned()
    } else {
        trimmed.to_owned()
    }
}

/// Allocates a new timestamped log file path for `game_label` and prunes old logs.
///
/// # Errors
///
/// Returns [`EngineError::WriteConfig`] if the log directory cannot be created.
pub fn prepare_run_log(base_dir: &Path, game_label: &str) -> Result<PathBuf, EngineError> {
    let slug = sanitize_log_slug(game_label);
    let game_dir = base_dir.join(slug);
    fs::create_dir_all(&game_dir).map_err(|source| EngineError::WriteConfig {
        path: game_dir.clone(),
        source,
    })?;

    prune_old_logs(&game_dir, MAX_LOGS_PER_GAME.saturating_sub(1));

    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let pid = std::process::id();
    Ok(game_dir.join(format!("{secs:012}-{pid}.log")))
}

/// Lists all game slugs that currently have recorded logs, sorted alphabetically.
///
/// # Errors
///
/// Returns [`EngineError::ReadConfig`] if `base_dir` exists but cannot be read.
pub fn list_logged_games(base_dir: &Path) -> Result<Vec<(String, usize)>, EngineError> {
    if !base_dir.is_dir() {
        return Ok(Vec::new());
    }

    let mut games = Vec::new();
    let entries = fs::read_dir(base_dir).map_err(|source| EngineError::ReadConfig {
        path: base_dir.to_path_buf(),
        source,
    })?;

    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir()
            && let Some(name) = path.file_name().and_then(|n| n.to_str())
        {
            let count = list_game_logs(base_dir, name)?.len();
            if count > 0 {
                games.push((name.to_owned(), count));
            }
        }
    }
    games.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(games)
}

/// Lists all log files for `game_label`, newest first.
///
/// # Errors
///
/// Returns [`EngineError::ReadConfig`] if the game's log directory exists but cannot be read.
pub fn list_game_logs(base_dir: &Path, game_label: &str) -> Result<Vec<PathBuf>, EngineError> {
    let slug = sanitize_log_slug(game_label);
    let game_dir = base_dir.join(slug);
    if !game_dir.is_dir() {
        return Ok(Vec::new());
    }

    let mut files = Vec::new();
    let entries = fs::read_dir(&game_dir).map_err(|source| EngineError::ReadConfig {
        path: game_dir,
        source,
    })?;

    for entry in entries.flatten() {
        let path = entry.path();
        if is_rigg_run_log(&path) {
            files.push(path);
        }
    }
    files.sort();
    files.reverse();
    Ok(files)
}

/// Returns the newest log file for `game_label`, if any.
///
/// # Errors
///
/// Returns [`EngineError::ReadConfig`] if the game's log directory cannot be read.
pub fn latest_game_log(base_dir: &Path, game_label: &str) -> Result<Option<PathBuf>, EngineError> {
    Ok(list_game_logs(base_dir, game_label)?.into_iter().next())
}

fn is_rigg_run_log(path: &Path) -> bool {
    if !path.is_file() || path.extension().and_then(|e| e.to_str()) != Some("log") {
        return false;
    }
    let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
        return false;
    };
    let Some((ts, pid)) = stem.split_once('-') else {
        return false;
    };
    !ts.is_empty()
        && !pid.is_empty()
        && ts.bytes().all(|b| b.is_ascii_digit())
        && pid.bytes().all(|b| b.is_ascii_digit())
}

fn prune_old_logs(game_dir: &Path, keep: usize) {
    let Ok(entries) = fs::read_dir(game_dir) else {
        return;
    };
    let mut files: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| is_rigg_run_log(p))
        .collect();
    files.sort();
    files.reverse();
    for old in files.into_iter().skip(keep) {
        drop(fs::remove_file(old));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prepares_lists_and_prunes_game_logs() {
        let dir = tempfile::tempdir().unwrap();
        let p1 = prepare_run_log(dir.path(), "Elden Ring").unwrap();
        fs::write(&p1, "line1\n").unwrap();

        let games = list_logged_games(dir.path()).unwrap();
        assert_eq!(games, vec![("elden-ring".to_owned(), 1)]);

        let latest = latest_game_log(dir.path(), "elden-ring").unwrap();
        assert_eq!(latest, Some(p1));
    }
}
