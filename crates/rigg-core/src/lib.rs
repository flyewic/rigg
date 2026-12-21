//! Pure domain logic for `rigg`: configuration schema, layer merging,
//! validation, and deterministic launch pipeline planning.
//!
//! This crate performs no I/O.

#![forbid(unsafe_code)]

pub mod config;
pub mod export;
pub mod plan;
pub mod validate;

pub use config::{
    Config, ConfigError, DisplayConfig, GameConfig, GamescopeConfig, Profile, RunnerConfig,
    ToolsConfig,
};
pub use export::{export_config_nix, export_game_nix};
pub use plan::{
    LaunchPlan, PlanError, PlanRequest, ProvenanceEntry, SettingSource, build_launch_plan,
};
pub use validate::{ValidationError, validate_config};
