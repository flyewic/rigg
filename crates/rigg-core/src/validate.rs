//! Configuration validation rules.

use std::collections::BTreeMap;

use thiserror::Error;

use crate::config::{Config, SCHEMA_VERSION};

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
    /// A game references a profile that does not exist in `profiles`.
    #[error("game `{game}` references unknown profile `{profile}`")]
    UnknownGameProfile {
        /// Game key in `config.games`.
        game: String,
        /// Missing profile name.
        profile: String,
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
    /// `default_runner` references a runner name that does not exist in `runners`.
    #[error("default_runner references unknown runner `{0}`")]
    UnknownDefaultRunner(String),
    /// A registered runner has an empty path.
    #[error("runner `{0}` has an empty path")]
    EmptyRunnerPath(String),
    /// A game references a runner name that does not exist in `runners`.
    #[error("game `{game}` references unknown runner `{runner}`")]
    UnknownGameRunner {
        /// Game key in `config.games`.
        game: String,
        /// Missing runner name.
        runner: String,
    },
    /// A companion app has an empty executable path.
    #[error("game `{game}` companion `{companion}` has an empty `exe`")]
    EmptyCompanionExe {
        /// Game key in `config.games`.
        game: String,
        /// Companion key in `game.companions`.
        companion: String,
    },
}

/// Validates `config`, returning all discovered [`ValidationError`]s.
///
/// # Errors
///
/// Returns `Err(errors)` with one or more validation failures.
pub fn validate_config(config: &Config) -> Result<(), Vec<ValidationError>> {
    let mut errors = Vec::new();

    if config.version != SCHEMA_VERSION {
        errors.push(ValidationError::UnsupportedVersion {
            found: config.version,
            expected: SCHEMA_VERSION,
        });
    }

    for profile in &config.default_profiles {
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

    for (name, runner) in &config.runners {
        if runner.path.trim().is_empty() {
            errors.push(ValidationError::EmptyRunnerPath(name.clone()));
        }
    }

    let mut steam_ids: BTreeMap<u64, String> = BTreeMap::new();
    for (game_name, game) in &config.games {
        for profile in &game.profiles {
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
        for (companion_name, companion) in &game.companions {
            if companion.exe.trim().is_empty() {
                errors.push(ValidationError::EmptyCompanionExe {
                    game: game_name.clone(),
                    companion: companion_name.clone(),
                });
            }
        }
        if let Some(app_id) = game.steam_app_id {
            if let Some(first) = steam_ids.get(&app_id) {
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

    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{GameConfig, Profile, RunnerConfig};

    #[test]
    fn valid_config_passes() {
        let mut config = Config::default();
        config.profiles.insert("hdr".into(), Profile::default());
        config.default_profiles.push("hdr".into());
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
    fn detects_missing_profiles_and_duplicate_steam_ids() {
        let mut config = Config {
            version: 99,
            default_profiles: vec!["missing".into()],
            ..Config::default()
        };
        config.games.insert(
            "a".into(),
            GameConfig {
                steam_app_id: Some(1234),
                profiles: vec!["nope".into()],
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
        assert_eq!(errs.len(), 4);
    }
}
