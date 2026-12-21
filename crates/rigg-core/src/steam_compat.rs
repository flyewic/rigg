//! Steam Play compatibility tool (`compatibilitytools.d`) launch planner.

use std::collections::BTreeMap;

use thiserror::Error;

use crate::config::{CompanionConfig, Config};
use crate::plan::{
    ExecMode, LaunchPlan, PlanError, PlanRequest, PlannedCompanion, build_launch_plan,
};

/// Errors produced while planning a Steam compatibility tool invocation.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum SteamCompatError {
    /// No Proton runner could be selected for this Steam launch.
    #[error(
        "no Proton runner configured for Steam compat mode (set `default_runner` or `games.<name>.runner`)"
    )]
    NoRunnerConfigured,
    /// Underlying launch planning failed.
    #[error(transparent)]
    Plan(#[from] PlanError),
}

/// Inputs passed by Steam when invoking `rigg steam-compat <verb> [args...]`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SteamCompatRequest {
    /// Steam compat verb (e.g. `"waitforexitandrun"`, `"run"`, `"runinprefix"`, `"getcompatpath"`).
    pub verb: String,
    /// Arguments following the verb (typically the game executable and its args).
    pub command: Vec<String>,
    /// Optional explicit `--game <name>` override (used by `rigg explain --steam-compat`).
    pub explicit_game: Option<String>,
    /// `SteamAppId` or `STEAM_COMPAT_APP_ID` from Steam's environment.
    pub steam_app_id: Option<u64>,
    /// `STEAM_COMPAT_DATA_PATH` from Steam's environment.
    pub compat_data_path: Option<String>,
    /// Path to `SteamLinuxRuntime_sniper/run` if discovered on the host.
    pub sniper_run_bin: Option<String>,
    /// Optional unit suffix (e.g. PID) for `systemd-run --unit`.
    pub scope_id: Option<String>,
}

/// Resolved Steam compatibility tool launch plan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SteamCompatPlan {
    /// Selected Proton runner name or path.
    pub runner_label: String,
    /// Resolved path to the Proton runner directory.
    pub runner_path: String,
    /// Whether this invocation is a full game launch (`waitforexitandrun`) vs utility verb.
    pub is_game_launch: bool,
    /// `STEAM_COMPAT_DATA_PATH` for prefix dep syncing, if present.
    pub compat_data_path: Option<String>,
    /// Underlying [`LaunchPlan`] ready for execution.
    pub launch: LaunchPlan,
}

/// Builds a [`SteamCompatPlan`] for a Steam compatibility tool invocation.
///
/// # Errors
///
/// Returns [`SteamCompatError`] if no Proton runner is configured or planning fails.
pub fn build_steam_compat_plan(
    config: &Config,
    req: &SteamCompatRequest,
) -> Result<SteamCompatPlan, SteamCompatError> {
    let matched_game = resolve_steam_game(config, req)?;
    let (runner_label, runner_path) = resolve_proton_runner(config, matched_game.as_deref())?;

    if runner_label == "native" {
        let plan_req = PlanRequest {
            command: req.command.clone(),
            explicit_game: matched_game,
            add_profiles: Vec::new(),
            remove_profiles: Vec::new(),
            extra_env: BTreeMap::new(),
            steam_app_id: req.steam_app_id,
            scope_id: req.scope_id.clone(),
            default_prefix_dir: None,
        };
        let launch = build_launch_plan(config, &plan_req)?;
        return Ok(SteamCompatPlan {
            runner_label,
            runner_path,
            is_game_launch: req.verb == "waitforexitandrun",
            compat_data_path: None,
            launch,
        });
    }

    let proton_bin = format!("{}/proton", runner_path.trim_end_matches('/'));

    let is_game_launch = req.verb == "waitforexitandrun";
    if !is_game_launch {
        let mut args = vec![req.verb.clone()];
        args.extend(req.command.iter().cloned());
        return Ok(SteamCompatPlan {
            runner_label,
            runner_path,
            is_game_launch: false,
            compat_data_path: req.compat_data_path.clone(),
            launch: LaunchPlan {
                program: proton_bin,
                args,
                working_dir: None,
                env: BTreeMap::new(),
                unset_env: Vec::new(),
                pre_hooks: Vec::new(),
                post_hooks: Vec::new(),
                deps: Vec::new(),
                companions: Vec::new(),
                matched_game,
                active_profiles: Vec::new(),
                provenance: Vec::new(),
            },
        });
    }

    let mut proton_argv = Vec::new();
    if let Some(sniper) = &req.sniper_run_bin {
        proton_argv.push(sniper.clone());
        proton_argv.push("--".to_owned());
    }
    proton_argv.push(proton_bin.clone());
    proton_argv.push(req.verb.clone());
    proton_argv.extend(req.command.iter().cloned());

    let mut extra_env = BTreeMap::new();
    if let Some(data_path) = &req.compat_data_path {
        extra_env.insert(
            "WINEPREFIX".to_owned(),
            format!("{}/pfx", data_path.trim_end_matches('/')),
        );
    }

    let plan_req = PlanRequest {
        command: proton_argv,
        explicit_game: matched_game.clone(),
        add_profiles: Vec::new(),
        remove_profiles: Vec::new(),
        extra_env,
        steam_app_id: req.steam_app_id,
        scope_id: req.scope_id.clone(),
        default_prefix_dir: None,
    };

    let mut launch = build_launch_plan(config, &plan_req)?;

    // Rewrite in-prefix auto-start companions to use `<runner>/proton runinprefix`
    // so trainers and overlays share Steam's exact wineserver and memory space.
    if let Some(game_name) = &matched_game
        && let Some(game) = config.games.get(game_name)
    {
        launch.companions = rewrite_steam_companions(
            &proton_bin,
            req.sniper_run_bin.as_deref(),
            game,
            &launch.env,
            &launch.unset_env,
        );
    }

    Ok(SteamCompatPlan {
        runner_label,
        runner_path,
        is_game_launch: true,
        compat_data_path: req.compat_data_path.clone(),
        launch,
    })
}

fn resolve_steam_game(
    config: &Config,
    req: &SteamCompatRequest,
) -> Result<Option<String>, SteamCompatError> {
    if let Some(explicit) = &req.explicit_game {
        if config.games.contains_key(explicit) {
            return Ok(Some(explicit.clone()));
        }
        return Err(SteamCompatError::Plan(PlanError::UnknownGame(
            explicit.clone(),
        )));
    }

    if let Some(app_id) = req.steam_app_id {
        for (name, game) in &config.games {
            if game.steam_app_id == Some(app_id) {
                return Ok(Some(name.clone()));
            }
        }
    }

    if let Some(exe) = req.command.first() {
        let exe_lower = exe.rsplit('/').next().unwrap_or(exe).to_ascii_lowercase();
        for (name, game) in &config.games {
            if let Some(needle) = &game.match_exe
                && !needle.is_empty()
                && exe_lower.contains(&needle.to_ascii_lowercase())
            {
                return Ok(Some(name.clone()));
            }
        }
    }

    Ok(None)
}

fn resolve_proton_runner(
    config: &Config,
    matched_game: Option<&str>,
) -> Result<(String, String), SteamCompatError> {
    let spec = matched_game
        .and_then(|name| config.games.get(name))
        .and_then(|game| game.runner.as_deref())
        .or(config.default_runner.as_deref());

    if let Some(runner_spec) = spec {
        if runner_spec == "native" {
            return Ok(("native".to_owned(), "native".to_owned()));
        }
        if runner_spec.starts_with('/') {
            return Ok((runner_spec.to_owned(), runner_spec.to_owned()));
        }
        let Some(runner) = config.runners.get(runner_spec) else {
            return Err(SteamCompatError::Plan(PlanError::UnknownRunner(
                runner_spec.to_owned(),
            )));
        };
        return Ok((runner_spec.to_owned(), runner.path.clone()));
    }

    if config.runners.len() == 1
        && let Some((name, runner)) = config.runners.iter().next()
    {
        return Ok((name.clone(), runner.path.clone()));
    }

    Err(SteamCompatError::NoRunnerConfigured)
}

fn rewrite_steam_companions(
    proton_bin: &str,
    sniper_run_bin: Option<&str>,
    game: &crate::config::GameConfig,
    base_env: &BTreeMap<String, String>,
    unset_env: &[String],
) -> Vec<PlannedCompanion> {
    let mut out = Vec::new();
    for (name, companion) in &game.companions {
        if !companion.auto_start {
            continue;
        }
        out.push(build_steam_companion(
            proton_bin,
            sniper_run_bin,
            name,
            companion,
            base_env,
            unset_env,
        ));
    }
    out
}

fn build_steam_companion(
    proton_bin: &str,
    sniper_run_bin: Option<&str>,
    name: &str,
    companion: &CompanionConfig,
    base_env: &BTreeMap<String, String>,
    unset_env: &[String],
) -> PlannedCompanion {
    let mut env = base_env.clone();
    for (key, value) in &companion.env {
        env.insert(key.clone(), value.clone());
    }

    let in_prefix = companion.in_prefix.unwrap_or_else(|| {
        let _ = ExecMode::Auto;
        std::path::Path::new(&companion.exe)
            .extension()
            .is_some_and(|ext| {
                ext.eq_ignore_ascii_case("exe")
                    || ext.eq_ignore_ascii_case("bat")
                    || ext.eq_ignore_ascii_case("msi")
            })
    });

    let (program, args) = if in_prefix {
        let mut argv = Vec::new();
        if let Some(sniper) = sniper_run_bin {
            argv.push(sniper.to_owned());
            argv.push("--".to_owned());
        }
        argv.push(proton_bin.to_owned());
        argv.push("runinprefix".to_owned());
        argv.push(companion.exe.clone());
        argv.extend(companion.args.iter().cloned());
        let mut iter = argv.into_iter();
        let prog = iter.next().unwrap_or_else(|| proton_bin.to_owned());
        (prog, iter.collect())
    } else {
        (companion.exe.clone(), companion.args.clone())
    };

    let working_dir = companion.working_dir.clone().or_else(|| {
        companion
            .exe
            .rsplit_once('/')
            .map(|(dir, _)| if dir.is_empty() { "/" } else { dir }.to_owned())
    });

    PlannedCompanion {
        name: name.to_owned(),
        program,
        args,
        working_dir,
        env,
        unset_env: unset_env.to_vec(),
        delay_ms: companion.delay_ms,
        kill_on_exit: companion.kill_on_exit,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{GameConfig, Profile, RunnerConfig};

    #[test]
    fn plans_steam_compat_launch_with_sniper_and_runinprefix_companion() {
        let mut config = Config {
            default_runner: Some("ge".into()),
            default_profiles: vec!["base".into()],
            ..Config::default()
        };
        config.runners.insert(
            "ge".into(),
            RunnerConfig {
                path: "/nix/store/proton-ge".into(),
                description: None,
            },
        );
        config.profiles.insert(
            "base".into(),
            Profile {
                gamemode: Some(true),
                ..Profile::default()
            },
        );
        config.games.insert(
            "elden-ring".into(),
            GameConfig {
                steam_app_id: Some(1_245_620),
                companions: BTreeMap::from([(
                    "trainer".into(),
                    CompanionConfig {
                        exe: "/var/games/tools/trainer.exe".into(),
                        delay_ms: 2000,
                        ..CompanionConfig::default()
                    },
                )]),
                overrides: Profile {
                    deps: vec!["vcrun2022".into()],
                    ..Profile::default()
                },
                ..GameConfig::default()
            },
        );

        let req = SteamCompatRequest {
            verb: "waitforexitandrun".into(),
            command: vec!["/steam/eldenring.exe".into()],
            steam_app_id: Some(1_245_620),
            compat_data_path: Some("/steam/compatdata/1245620".into()),
            sniper_run_bin: Some("/steam/SteamLinuxRuntime_sniper/run".into()),
            ..SteamCompatRequest::default()
        };

        let plan = build_steam_compat_plan(&config, &req).unwrap();
        assert_eq!(plan.runner_label, "ge");
        assert_eq!(plan.launch.program, "gamemoderun");
        assert_eq!(
            plan.launch.args,
            vec![
                "/steam/SteamLinuxRuntime_sniper/run",
                "--",
                "/nix/store/proton-ge/proton",
                "waitforexitandrun",
                "/steam/eldenring.exe",
            ]
        );
        assert_eq!(
            plan.launch.env.get("WINEPREFIX").map(String::as_str),
            Some("/steam/compatdata/1245620/pfx")
        );
        assert_eq!(plan.launch.deps, vec!["vcrun2022"]);
        assert_eq!(plan.launch.companions.len(), 1);
        assert_eq!(
            plan.launch.companions[0].program,
            "/steam/SteamLinuxRuntime_sniper/run"
        );
        assert_eq!(
            plan.launch.companions[0].args,
            vec![
                "--",
                "/nix/store/proton-ge/proton",
                "runinprefix",
                "/var/games/tools/trainer.exe",
            ]
        );
    }
}
