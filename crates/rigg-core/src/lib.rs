//! Pure domain logic for `rigg`: configuration schema, layer merging,
//! validation, and deterministic launch pipeline planning.
//!
//! This crate performs no I/O.

#![forbid(unsafe_code)]

pub mod config;
pub mod deps;
pub mod export;
pub mod fixes;
pub mod plan;
pub mod saves;
pub mod steam_compat;
pub mod validate;

pub use config::{
    CompanionConfig, Config, ConfigError, DisplayConfig, GameConfig, GamescopeConfig, Profile,
    RunnerConfig, ToolsConfig,
};
pub use deps::{
    CURATED_DEPS, DepEntry, TomlEditError, add_game_deps_toml, format_fzf_line, parse_fzf_verb,
    remove_game_deps_toml,
};
pub use export::{export_config_nix, export_game_nix};
pub use fixes::{
    BuiltinFix, FixRecipe, LutrisGameHit, apply_fix_toml, builtin_fixes, find_builtin_fix,
    parse_lutris_installers_json, parse_lutris_search_json,
};
pub use plan::{
    ExecMode, LaunchMode, LaunchPlan, PlanError, PlanRequest, PlannedCompanion, ProvenanceEntry,
    SettingSource, build_exec_plan, build_launch_plan,
};
pub use saves::{
    PlannedSaveMount, append_pressure_vessel_rw, expand_save_prefix_path, has_path_traversal,
    plan_save_mounts, sanitize_save_slug,
};
pub use steam_compat::{
    SteamCompatError, SteamCompatPlan, SteamCompatRequest, build_steam_compat_plan,
};
pub use validate::{ValidationError, ValidationMode, validate_config, validate_config_with_mode};
