//! Execution and filesystem orchestration for `rigg`.

#![forbid(unsafe_code)]

pub mod config_loader;
pub mod exec;

use std::path::PathBuf;

use thiserror::Error;

pub use config_loader::{ConfigPaths, LoadedConfig, default_prefix_dir, load_config, load_file};
pub use exec::{ExecutionOutcome, execute_plan, list_active_scopes, spawn_shell, stop_scope};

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
    /// Failed to query or stop a systemd user scope.
    #[error("systemctl failed: {0}")]
    SystemctlFailed(String),
}
