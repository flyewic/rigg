//! Execution and filesystem orchestration for `rigg`.

#![forbid(unsafe_code)]

pub mod config_loader;
pub mod deps;
pub mod exec;
pub mod steam_compat;

use std::path::PathBuf;

use thiserror::Error;

pub use config_loader::{ConfigPaths, LoadedConfig, default_prefix_dir, load_config, load_file};
pub use deps::{
    DepsMutation, install_winetricks_deps, mutate_overrides_deps, pick_deps_with_fzf,
    pick_game_with_fzf,
};
pub use exec::{ExecutionOutcome, execute_plan, list_active_scopes, spawn_shell, stop_scope};
pub use steam_compat::{discover_sniper_run, sync_missing_prefix_deps};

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
    /// Failed to parse a configuration file.
    #[error("failed to parse config `{path}`: {source}")]
    ParseConfig {
        /// File path that failed to parse.
        path: PathBuf,
        /// Underlying parse error.
        source: rigg_core::ConfigError,
    },
    /// A pre-launch hook failed.
    #[error("pre-hook `{command}` failed: {detail}")]
    PreHookFailed {
        /// Shell command string that failed.
        command: String,
        /// Failure detail.
        detail: String,
    },
    /// Failed to spawn the planned game command.
    #[error("failed to spawn `{program}`: {source}")]
    SpawnFailed {
        /// Program that failed to spawn.
        program: String,
        /// Underlying I/O error.
        source: std::io::Error,
    },
    /// Failed to write a configuration file to disk.
    #[error("failed to write config `{path}`: {source}")]
    WriteConfig {
        /// File path that could not be written.
        path: PathBuf,
        /// Underlying I/O error.
        source: std::io::Error,
    },
    /// Failed to edit `overrides.toml`.
    #[error("failed to edit `{path}`: {source}")]
    EditOverrides {
        /// File path that could not be edited.
        path: PathBuf,
        /// Underlying TOML edit error.
        source: rigg_core::TomlEditError,
    },
    /// Failed to query or stop a systemd user scope.
    #[error("systemctl failed: {0}")]
    SystemctlFailed(String),
    /// An interactive helper tool (e.g. `fzf`) failed.
    #[error("tool `{tool}` failed: {detail}")]
    ToolFailed {
        /// Tool binary name.
        tool: String,
        /// Failure detail.
        detail: String,
    },
}
