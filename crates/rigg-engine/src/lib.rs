//! Execution and filesystem orchestration for `rigg`.

#![forbid(unsafe_code)]

pub mod config_loader;
pub mod deps;
pub mod exec;
pub mod fixes;
pub mod logs;
pub mod saves;
pub mod steam_compat;

use std::path::PathBuf;

use thiserror::Error;

pub use config_loader::{ConfigPaths, LoadedConfig, default_prefix_dir, load_config, load_file};
pub use deps::{
    DepsMutation, WinetricksRuntime, install_winetricks_deps, mutate_overrides_deps,
    pick_deps_with_fzf, pick_game_with_fzf, write_atomic,
};
pub use exec::{
    ExecutionOutcome, execute_plan, execute_plan_with_log, list_active_scopes, spawn_shell,
    stop_scope,
};
pub use fixes::{apply_fix_to_overrides, fetch_lutris_installers, search_lutris_games};
pub use logs::{
    default_log_dir, latest_game_log, list_game_logs, list_logged_games, prepare_run_log,
    sanitize_log_slug,
};
pub use saves::{
    SaveMountAction, default_ludusavi_backup_dir, default_saves_dir, run_ludusavi_backup,
    run_ludusavi_restore, snapshot_game_saves, sync_save_mounts,
};
pub use steam_compat::{
    discover_sniper_run, discover_steam_compatdata_prefix, ensure_proton_prefix_initialized,
    sync_missing_prefix_deps,
};

/// Errors produced by `rigg-engine`.
#[derive(Debug, Error)]
pub enum EngineError {
    /// Failed to read a configuration file from disk.
    #[error("failed to read config `{path}`: {source}")]
    ReadConfig {
        /// File path that could not be read.
        path: PathBuf,
        /// Underlying I/O error.
        source: std::io::Error,
    },
    /// Failed to write a configuration or state file to disk.
    #[error("failed to write file `{path}`: {source}")]
    WriteConfig {
        /// File path that could not be written.
        path: PathBuf,
        /// Underlying I/O error.
        source: std::io::Error,
    },
    /// Failed to parse a configuration file.
    #[error("failed to parse config `{path}`: {source}")]
    ParseConfig {
        /// File path that failed to parse.
        path: PathBuf,
        /// Underlying parse error.
        source: rigg_core::ConfigError,
    },
    /// Failed to edit `overrides.toml`.
    #[error("failed to edit `{path}`: {source}")]
    EditOverrides {
        /// File path that could not be edited.
        path: PathBuf,
        /// Underlying TOML edit error.
        source: rigg_core::TomlEditError,
    },
    /// A pre-launch hook failed.
    #[error("pre-hook `{command}` failed: {detail}")]
    PreHookFailed {
        /// Shell command string that failed.
        command: String,
        /// Failure detail.
        detail: String,
    },
    /// Failed to spawn or wait on the planned game command.
    #[error("failed to spawn `{program}`: {source}")]
    SpawnFailed {
        /// Program that failed to spawn.
        program: String,
        /// Underlying I/O error.
        source: std::io::Error,
        /// Any post-hook errors collected during teardown after spawn failure.
        post_hook_errors: Vec<String>,
    },
    /// `winetricks` was requested without a resolved `WINEPREFIX`.
    #[error(
        "refusing to run winetricks without a resolved WINEPREFIX (configure `runner`, `prefix`, or `umu_id` for this game)"
    )]
    MissingWinePrefix,
    /// Failed to query or stop a systemd user scope.
    #[error("systemctl failed: {0}")]
    SystemctlFailed(String),
    /// An interactive or auxiliary helper tool (e.g. `fzf`, `winetricks`) failed.
    #[error("tool `{tool}` failed: {detail}")]
    ToolFailed {
        /// Tool binary name.
        tool: String,
        /// Failure detail.
        detail: String,
    },
}
