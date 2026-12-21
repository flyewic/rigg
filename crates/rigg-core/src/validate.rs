//! Configuration validation rules.

use std::collections::BTreeMap;

use thiserror::Error;

use crate::config::{Config, DisplayConfig, GamescopeConfig, Profile, SCHEMA_VERSION};

/// Controls whether cross-layer references (profiles/runners) must exist in this single file.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ValidationMode {
    /// Validate all references (use for merged configs or standalone system configs).
    #[default]
    Full,
    /// Validate schema, paths, dimensions, and keys without requiring cross-layer profile/runner definitions.
    Partial,
}

/// A validation error discovered in a [`Config`].
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ValidationError {
    /// Unsupported schema version.
    #[error("unsupported config version {found} (expected {expected})")]
    UnsupportedVersion {
        /// Version found in the config.
        found: u32,
        /// Expected schema version.
        expected: u32,
    },
    /// A profile listed in `default_profiles` does not exist in `profiles`.
    #[error("default_profiles references unknown profile `{0}`")]
    UnknownDefaultProfile(String),
    /// `default_runner` references a runner name that does not exist in `runners`.
    #[error("default_runner references unknown runner `{0}`")]
    UnknownDefaultRunner(String),
    /// A registered runner uses the reserved name `"native"`.
    #[error("runner name `native` is reserved for native Linux execution")]
    ReservedRunnerName,
    /// A registered runner has an empty path.
    #[error("runner `{0}` has an empty path")]
    EmptyRunnerPath(String),
    /// A game references a profile that does not exist in `profiles`.
    #[error("game `{game}` references unknown profile `{profile}`")]
    UnknownGameProfile {
        /// Game key in `config.games`.
        game: String,
        /// Missing profile name.
        profile: String,
    },
    /// A game references a runner name that does not exist in `runners`.
    #[error("game `{game}` references unknown runner `{runner}`")]
    UnknownGameRunner {
        /// Game key in `config.games`.
        game: String,
        /// Missing runner name.
        runner: String,
    },
    /// A companion app has an empty or missing executable path.
    #[error("game `{game}` companion `{companion}` has an empty `exe`")]
    EmptyCompanionExe {
        /// Game key in `config.games`.
        game: String,
        /// Companion key in `game.companions`.
        companion: String,
    },
    /// Two games claim the same `steam_app_id`.
    #[error("duplicate steam_app_id {app_id} on games `{first}` and `{second}`")]
    DuplicateSteamAppId {
        /// Conflicting Steam AppID.
        app_id: u64,
        /// First game claiming the AppID.
        first: String,
        /// Second game claiming the AppID.
        second: String,
    },
    /// A field that must be non-empty was empty or whitespace-only.
    #[error("field `{0}` must not be empty")]
    EmptyField(String),
    /// A numeric field that must be non-zero was set to `0`.
    #[error("field `{0}` must be greater than zero")]
    ZeroValue(String),
    /// An environment variable name is empty or contains invalid characters (`=`, `\0`).
    #[error("invalid environment variable name `{key}` in `{context}`")]
    InvalidEnvKey {
        /// Config location of the invalid env key.
        context: String,
        /// Invalid variable name.
        key: String,
    },
    /// A declared savegame path is empty or attempts parent-directory traversal (`..`).
    #[error("game `{game}` has invalid save path `{path}`")]
    InvalidSavePath {
        /// Game key in `config.games`.
        game: String,
        /// Invalid save path specification.
        path: String,
    },
    /// `saves_dir` contains a colon (`:`), which breaks `PRESSURE_VESSEL_FILESYSTEMS_RW`.
    #[error("`saves_dir` (`{0}`) must not contain `:`")]
    InvalidSavesDir(String),
}

/// Validates `config` in [`ValidationMode::Full`], returning all discovered [`ValidationError`]s.
///
/// # Errors
///
/// Returns `Err(errors)` with one or more validation failures.
pub fn validate_config(config: &Config) -> Result<(), Vec<ValidationError>> {
    validate_config_with_mode(config, ValidationMode::Full)
}

/// Validates `config` using the specified [`ValidationMode`].
///
/// # Errors
///
/// Returns `Err(errors)` with one or more validation failures.
pub fn validate_config_with_mode(
    config: &Config,
    mode: ValidationMode,
) -> Result<(), Vec<ValidationError>> {
    let mut errors = Vec::new();
    let check_refs = mode == ValidationMode::Full;

    let version = config.effective_version();
    if version != SCHEMA_VERSION {
        errors.push(ValidationError::UnsupportedVersion {
            found: version,
            expected: SCHEMA_VERSION,
        });
    }

    validate_tools(config, &mut errors);
    validate_display(&config.display, "display", &mut errors);

    if check_refs {
        for profile in config.default_profiles_slice() {
            if !config.profiles.contains_key(profile) {
                errors.push(ValidationError::UnknownDefaultProfile(profile.clone()));
            }
        }
        if let Some(runner) = &config.default_runner
            && runner != "native"
            && !runner.starts_with('/')
            && !config.runners.contains_key(runner)
        {
            errors.push(ValidationError::UnknownDefaultRunner(runner.clone()));
        }
    }

    for (name, runner) in &config.runners {
        if name == "native" {
            errors.push(ValidationError::ReservedRunnerName);
        }
        if runner.path.trim().is_empty() {
            errors.push(ValidationError::EmptyRunnerPath(name.clone()));
        }
    }

    for (name, profile) in &config.profiles {
        validate_profile(profile, &format!("profiles.{name}"), &mut errors);
    }

    validate_games(config, check_refs, &mut errors);

    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

fn validate_tools(config: &Config, errors: &mut Vec<ValidationError>) {
    let fields = [
        ("saves_dir", config.saves_dir.as_deref()),
        ("tools.systemd_run", config.tools.systemd_run.as_deref()),
        ("tools.gamemoderun", config.tools.gamemoderun.as_deref()),
        ("tools.gamescope", config.tools.gamescope.as_deref()),
        ("tools.mangohud", config.tools.mangohud.as_deref()),
        ("tools.umu_run", config.tools.umu_run.as_deref()),
        ("tools.winetricks", config.tools.winetricks.as_deref()),
        ("tools.fzf", config.tools.fzf.as_deref()),
        ("tools.ludusavi", config.tools.ludusavi.as_deref()),
    ];
    for (name, val) in fields {
        if let Some(s) = val
            && s.trim().is_empty()
        {
            errors.push(ValidationError::EmptyField(name.to_owned()));
        }
    }
    if let Some(dir) = config.saves_dir.as_deref()
        && dir.contains(':')
    {
        errors.push(ValidationError::InvalidSavesDir(dir.to_owned()));
    }
}

fn validate_display(display: &DisplayConfig, prefix: &str, errors: &mut Vec<ValidationError>) {
    if display.width == Some(0) {
        errors.push(ValidationError::ZeroValue(format!("{prefix}.width")));
    }
    if display.height == Some(0) {
        errors.push(ValidationError::ZeroValue(format!("{prefix}.height")));
    }
    if display.refresh == Some(0) {
        errors.push(ValidationError::ZeroValue(format!("{prefix}.refresh")));
    }
}

fn validate_gamescope(gs: &GamescopeConfig, prefix: &str, errors: &mut Vec<ValidationError>) {
    if gs.width == Some(0) {
        errors.push(ValidationError::ZeroValue(format!("{prefix}.width")));
    }
    if gs.height == Some(0) {
        errors.push(ValidationError::ZeroValue(format!("{prefix}.height")));
    }
    if gs.refresh == Some(0) {
        errors.push(ValidationError::ZeroValue(format!("{prefix}.refresh")));
    }
}

fn validate_profile(profile: &Profile, prefix: &str, errors: &mut Vec<ValidationError>) {
    if let Some(gs) = &profile.gamescope {
        validate_gamescope(gs, &format!("{prefix}.gamescope"), errors);
    }
    for key in profile.env.keys() {
        if !is_valid_env_key(key) {
            errors.push(ValidationError::InvalidEnvKey {
                context: format!("{prefix}.env"),
                key: key.clone(),
            });
        }
    }
    for key in &profile.unset_env {
        if !is_valid_env_key(key) {
            errors.push(ValidationError::InvalidEnvKey {
                context: format!("{prefix}.unset_env"),
                key: key.clone(),
            });
        }
    }
}

#[expect(
    clippy::fn_params_excessive_bools,
    reason = "internal helper gated by ValidationMode"
)]
fn validate_games(config: &Config, check_refs: bool, errors: &mut Vec<ValidationError>) {
    let mut steam_ids: BTreeMap<u64, String> = BTreeMap::new();
    for (game_name, game) in &config.games {
        let prefix = format!("games.{game_name}");
        if check_refs {
            for profile in game.profiles_slice() {
                if !config.profiles.contains_key(profile) {
                    errors.push(ValidationError::UnknownGameProfile {
                        game: game_name.clone(),
                        profile: profile.clone(),
                    });
                }
            }
            if let Some(runner) = &game.runner
                && runner != "native"
                && !runner.starts_with('/')
                && !config.runners.contains_key(runner)
            {
                errors.push(ValidationError::UnknownGameRunner {
                    game: game_name.clone(),
                    runner: runner.clone(),
                });
            }
        }

        for (field, value) in [
            ("exe", game.exe.as_deref()),
            ("prefix", game.prefix.as_deref()),
            ("working_dir", game.working_dir.as_deref()),
            ("match_exe", game.match_exe.as_deref()),
            ("ludusavi_name", game.ludusavi_name.as_deref()),
        ] {
            if let Some(s) = value
                && s.trim().is_empty()
            {
                errors.push(ValidationError::EmptyField(format!("{prefix}.{field}")));
            }
        }

        for save_path in game.saves_slice() {
            if save_path.trim().is_empty() || crate::saves::has_path_traversal(save_path) {
                errors.push(ValidationError::InvalidSavePath {
                    game: game_name.clone(),
                    path: save_path.clone(),
                });
            }
        }

        for (companion_name, companion) in &game.companions {
            if check_refs
                && companion
                    .exe
                    .as_deref()
                    .is_none_or(|exe| exe.trim().is_empty())
            {
                errors.push(ValidationError::EmptyCompanionExe {
                    game: game_name.clone(),
                    companion: companion_name.clone(),
                });
            }
            for key in companion.env.keys() {
                if !is_valid_env_key(key) {
                    errors.push(ValidationError::InvalidEnvKey {
                        context: format!("{prefix}.companions.{companion_name}.env"),
                        key: key.clone(),
                    });
                }
            }
        }

        validate_profile(&game.overrides, &prefix, errors);

        if let Some(app_id) = game.steam_app_id {
            if app_id == 0 {
                errors.push(ValidationError::ZeroValue(format!("{prefix}.steam_app_id")));
            } else if let Some(first) = steam_ids.get(&app_id) {
                errors.push(ValidationError::DuplicateSteamAppId {
                    app_id,
                    first: first.clone(),
                    second: game_name.clone(),
                });
            } else {
                steam_ids.insert(app_id, game_name.clone());
            }
        }
    }
}

fn is_valid_env_key(key: &str) -> bool {
    !key.is_empty() && !key.contains('=') && !key.contains('\0')
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{GameConfig, Profile, RunnerConfig};

    #[test]
    fn valid_config_passes() {
        let mut config = Config {
            default_profiles: Some(vec!["hdr".into()]),
            ..Config::default()
        };
        config.profiles.insert("hdr".into(), Profile::default());
        config.runners.insert(
            "ge".into(),
            RunnerConfig {
                path: "/nix/store/fake-proton-ge".into(),
                description: None,
            },
        );
        assert_eq!(validate_config(&config), Ok(()));
    }

    #[test]
    fn partial_mode_allows_cross_layer_references() {
        let mut config = Config {
            default_profiles: Some(vec!["from-system".into()]),
            default_runner: Some("ge".into()),
            ..Config::default()
        };
        config.games.insert(
            "elden-ring".into(),
            GameConfig {
                steam_app_id: Some(1_245_620),
                profiles: Some(vec!["hdr".into()]),
                ..GameConfig::default()
            },
        );
        assert_eq!(
            validate_config_with_mode(&config, ValidationMode::Partial),
            Ok(())
        );
        assert!(validate_config(&config).is_err());
    }

    #[test]
    fn detects_missing_profiles_duplicate_ids_and_zero_dimensions() {
        let mut config = Config {
            version: Some(99),
            default_profiles: Some(vec!["missing".into()]),
            display: DisplayConfig {
                width: Some(0),
                ..DisplayConfig::default()
            },
            ..Config::default()
        };
        config.games.insert(
            "a".into(),
            GameConfig {
                steam_app_id: Some(1234),
                profiles: Some(vec!["nope".into()]),
                ..GameConfig::default()
            },
        );
        config.games.insert(
            "b".into(),
            GameConfig {
                steam_app_id: Some(1234),
                ..GameConfig::default()
            },
        );

        let errs = validate_config(&config).unwrap_err();
        assert_eq!(errs.len(), 5);
    }
}
