//! Steam Play compatibility tool (`compatibilitytools.d`) launch planner.

use std::collections::BTreeMap;

use thiserror::Error;

use crate::config::{CompanionConfig, Config};
use crate::plan::{
    LaunchMode, LaunchPlan, PlanError, PlanRequest, PlannedCompanion, ProvenanceEntry,
    SettingSource, basename, build_launch_plan, is_windows_executable, parent_dir,
};
use crate::saves::{append_pressure_vessel_rw, plan_save_mounts};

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
    /// Profiles explicitly added on the CLI (used by `rigg explain --steam-compat`).
    pub add_profiles: Vec<String>,
    /// Profiles explicitly removed on the CLI (used by `rigg explain --steam-compat`).
    pub remove_profiles: Vec<String>,
    /// Extra environment variables passed on the CLI (used by `rigg explain --steam-compat`).
    pub extra_env: BTreeMap<String, String>,
    /// `SteamAppId` or `STEAM_COMPAT_APP_ID` from Steam's environment.
    pub steam_app_id: Option<u64>,
    /// `STEAM_COMPAT_DATA_PATH` from Steam's environment.
    pub compat_data_path: Option<String>,
    /// Path to `SteamLinuxRuntime_sniper/run` if discovered on the host.
    pub sniper_run_bin: Option<String>,
    /// Optional unit suffix (e.g. PID) for `systemd-run --unit`.
    pub scope_id: Option<String>,
    /// Optional base directory used for external savegame storage when `config.saves_dir` is unset.
    pub default_saves_dir: Option<String>,
}

/// Resolved Steam compatibility tool launch plan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SteamCompatPlan {
    /// Selected Proton runner name or path (`"native"` for native Linux games).
    pub runner_label: String,
    /// Resolved path to the Proton runner directory (`"native"` for native Linux games).
    pub runner_path: String,
    /// Whether this invocation is a full game launch (`waitforexitandrun`).
    pub is_game_launch: bool,
    /// Whether this invocation is a no-op (e.g. `destroy`/`getcompatpath` on a `native` game).
    pub is_noop: bool,
    /// `STEAM_COMPAT_DATA_PATH` for prefix dep syncing, if present.
    pub compat_data_path: Option<String>,
    /// Sniper runtime binary path if discovered.
    pub sniper_run_bin: Option<String>,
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
    let is_game_launch = req.verb == "waitforexitandrun" || req.verb == "run";

    if runner_label == "native" {
        return plan_native_steam_compat(config, req, matched_game, is_game_launch);
    }

    let proton_bin = format!("{}/proton", runner_path.trim_end_matches('/'));
    let wineprefix = req
        .compat_data_path
        .as_deref()
        .map(|data_path| format!("{}/pfx", data_path.trim_end_matches('/')));

    if !is_game_launch {
        return plan_utility_proton_verb(
            req,
            matched_game,
            runner_label,
            runner_path,
            proton_bin,
            wineprefix,
        );
    }

    if req.command.is_empty() {
        return Err(SteamCompatError::Plan(PlanError::EmptyCommand));
    }

    let mut proton_argv = Vec::new();
    if let Some(sniper) = &req.sniper_run_bin {
        proton_argv.push(sniper.clone());
        proton_argv.push("--".to_owned());
    }
    proton_argv.push(proton_bin.clone());
    proton_argv.push(req.verb.clone());
    proton_argv.extend(req.command.iter().cloned());

    let scope_name = matched_game
        .clone()
        .or_else(|| req.command.first().map(|c| basename(c).to_owned()));

    let plan_req = PlanRequest {
        command: proton_argv,
        explicit_game: matched_game.clone(),
        add_profiles: req.add_profiles.clone(),
        remove_profiles: req.remove_profiles.clone(),
        extra_env: req.extra_env.clone(),
        steam_app_id: req.steam_app_id,
        scope_id: req.scope_id.clone(),
        default_prefix_dir: None,
        default_saves_dir: req.default_saves_dir.clone(),
        launch_mode: LaunchMode::SteamCompat,
        scope_name_override: scope_name,
    };

    let mut launch = build_launch_plan(config, &plan_req)?;

    // Build pre-wrapper env (excluding wrapper-derived vars like MANGOHUD_CONFIG / ENABLE_HDR_WSI)
    // and inject Steam's WINEPREFIX with `derived:steam` provenance.
    if let Some(pfx) = wineprefix
        && !launch.env.contains_key("WINEPREFIX")
    {
        launch.env.insert("WINEPREFIX".to_owned(), pfx.clone());
        launch.unset_env.retain(|k| k != "WINEPREFIX");
        launch.provenance.push(ProvenanceEntry {
            key: "env.WINEPREFIX".to_owned(),
            value: pfx,
            source: SettingSource::Derived("steam".to_owned()),
        });
    }

    if let Some(game_name) = &matched_game
        && let Some(game) = config.games.get(game_name)
    {
        apply_steam_save_mounts(&mut launch, config, req, game_name, game);

        let mut companion_base_env = launch.env.clone();
        companion_base_env.remove("MANGOHUD_CONFIG");
        companion_base_env.remove("ENABLE_HDR_WSI");
        launch.companions = rewrite_steam_companions(
            &proton_bin,
            req.sniper_run_bin.as_deref(),
            game,
            &companion_base_env,
            &launch.unset_env,
        );
    }

    Ok(SteamCompatPlan {
        runner_label,
        runner_path,
        is_game_launch: true,
        is_noop: false,
        compat_data_path: req.compat_data_path.clone(),
        sniper_run_bin: req.sniper_run_bin.clone(),
        launch,
    })
}

#[expect(
    clippy::fn_params_excessive_bools,
    reason = "single mode flag from verb classification"
)]
fn plan_native_steam_compat(
    config: &Config,
    req: &SteamCompatRequest,
    matched_game: Option<String>,
    is_game_launch: bool,
) -> Result<SteamCompatPlan, SteamCompatError> {
    if !is_game_launch {
        return Ok(SteamCompatPlan {
            runner_label: "native".to_owned(),
            runner_path: "native".to_owned(),
            is_game_launch: false,
            is_noop: true,
            compat_data_path: None,
            sniper_run_bin: None,
            launch: empty_plan(matched_game),
        });
    }
    if req.command.is_empty() {
        return Err(SteamCompatError::Plan(PlanError::EmptyCommand));
    }
    let scope_name = req.command.first().map(|c| basename(c).to_owned());
    let plan_req = PlanRequest {
        command: req.command.clone(),
        explicit_game: matched_game,
        add_profiles: req.add_profiles.clone(),
        remove_profiles: req.remove_profiles.clone(),
        extra_env: req.extra_env.clone(),
        steam_app_id: req.steam_app_id,
        scope_id: req.scope_id.clone(),
        default_prefix_dir: None,
        default_saves_dir: req.default_saves_dir.clone(),
        launch_mode: LaunchMode::SteamCompat,
        scope_name_override: scope_name,
    };
    let launch = build_launch_plan(config, &plan_req)?;
    Ok(SteamCompatPlan {
        runner_label: "native".to_owned(),
        runner_path: "native".to_owned(),
        is_game_launch: true,
        is_noop: false,
        compat_data_path: None,
        sniper_run_bin: None,
        launch,
    })
}

fn plan_utility_proton_verb(
    req: &SteamCompatRequest,
    matched_game: Option<String>,
    runner_label: String,
    runner_path: String,
    proton_bin: String,
    wineprefix: Option<String>,
) -> Result<SteamCompatPlan, SteamCompatError> {
    let mut command_line = Vec::new();
    if let Some(sniper) = &req.sniper_run_bin {
        command_line.push(sniper.clone());
        command_line.push("--".to_owned());
    }
    command_line.push(proton_bin);
    command_line.push(req.verb.clone());
    command_line.extend(req.command.iter().cloned());

    let mut env = BTreeMap::new();
    if let Some(pfx) = wineprefix {
        env.insert("WINEPREFIX".to_owned(), pfx);
    }

    let mut iter = command_line.into_iter();
    let program = iter.next().ok_or(PlanError::EmptyCommand)?;
    let args: Vec<String> = iter.collect();

    Ok(SteamCompatPlan {
        runner_label,
        runner_path,
        is_game_launch: false,
        is_noop: false,
        compat_data_path: req.compat_data_path.clone(),
        sniper_run_bin: req.sniper_run_bin.clone(),
        launch: LaunchPlan {
            program,
            args,
            working_dir: None,
            env,
            unset_env: Vec::new(),
            pre_hooks: Vec::new(),
            post_hooks: Vec::new(),
            deps: Vec::new(),
            companions: Vec::new(),
            save_mounts: Vec::new(),
            save_backup: false,
            ludusavi_name: None,
            scope_label: matched_game.clone().unwrap_or_else(|| "steam".to_owned()),
            matched_game,
            active_profiles: Vec::new(),
            provenance: Vec::new(),
        },
    })
}

fn empty_plan(matched_game: Option<String>) -> LaunchPlan {
    LaunchPlan {
        program: String::new(),
        args: Vec::new(),
        working_dir: None,
        env: BTreeMap::new(),
        unset_env: Vec::new(),
        pre_hooks: Vec::new(),
        post_hooks: Vec::new(),
        deps: Vec::new(),
        companions: Vec::new(),
        save_mounts: Vec::new(),
        save_backup: false,
        ludusavi_name: None,
        scope_label: matched_game.clone().unwrap_or_else(|| "steam".to_owned()),
        matched_game,
        active_profiles: Vec::new(),
        provenance: Vec::new(),
    }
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
        let exe_lower = basename(exe).to_ascii_lowercase();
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

fn apply_steam_save_mounts(
    launch: &mut LaunchPlan,
    config: &Config,
    req: &SteamCompatRequest,
    game_name: &str,
    game: &crate::config::GameConfig,
) {
    let saves = game.saves_slice();
    if saves.is_empty() || !launch.save_mounts.is_empty() {
        return;
    }
    let Some(saves_dir) = config
        .saves_dir
        .as_deref()
        .or(req.default_saves_dir.as_deref())
        .filter(|dir| !dir.trim().is_empty())
    else {
        return;
    };
    let Some(pfx) = launch.env.get("WINEPREFIX").cloned() else {
        return;
    };
    launch.save_mounts = plan_save_mounts(saves_dir, game_name, &pfx, saves);
    if !launch.save_mounts.is_empty() {
        let joined = append_pressure_vessel_rw(&mut launch.env, saves_dir);
        launch
            .unset_env
            .retain(|k| k != "PRESSURE_VESSEL_FILESYSTEMS_RW");
        launch.provenance.push(ProvenanceEntry {
            key: "env.PRESSURE_VESSEL_FILESYSTEMS_RW".to_owned(),
            value: joined,
            source: SettingSource::Derived("saves".to_owned()),
        });
    }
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
        if !companion.auto_start_enabled() {
            continue;
        }
        if let Some(planned) = build_steam_companion(
            proton_bin,
            sniper_run_bin,
            name,
            companion,
            base_env,
            unset_env,
        ) {
            out.push(planned);
        }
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
) -> Option<PlannedCompanion> {
    let comp_exe = companion.exe.as_deref().filter(|s| !s.trim().is_empty())?;
    let mut env = base_env.clone();
    let mut comp_unset = unset_env.to_vec();
    for (key, value) in &companion.env {
        env.insert(key.clone(), value.clone());
        comp_unset.retain(|existing| existing != key);
    }

    let in_prefix = companion
        .in_prefix
        .unwrap_or_else(|| is_windows_executable(comp_exe));

    let (program, args) = if in_prefix {
        let mut argv = Vec::new();
        if let Some(sniper) = sniper_run_bin {
            argv.push(sniper.to_owned());
            argv.push("--".to_owned());
        }
        argv.push(proton_bin.to_owned());
        argv.push("runinprefix".to_owned());
        argv.push(comp_exe.to_owned());
        argv.extend(companion.args_slice().iter().cloned());
        let mut iter = argv.into_iter();
        let prog = iter.next().unwrap_or_else(|| proton_bin.to_owned());
        (prog, iter.collect())
    } else {
        (comp_exe.to_owned(), companion.args_slice().to_vec())
    };

    Some(PlannedCompanion {
        name: name.to_owned(),
        program,
        args,
        working_dir: companion
            .working_dir
            .clone()
            .or_else(|| parent_dir(comp_exe)),
        env,
        unset_env: comp_unset,
        delay_ms: companion.delay_ms_value(),
        kill_on_exit: companion.kill_on_exit_enabled(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{GameConfig, Profile, RunnerConfig};

    #[test]
    fn plans_steam_compat_launch_with_sniper_and_runinprefix_companion() {
        let mut config = Config {
            default_runner: Some("ge".into()),
            default_profiles: Some(vec!["base".into()]),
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
                        exe: Some("/var/games/tools/trainer.exe".into()),
                        delay_ms: Some(2000),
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
        assert!(!plan.is_noop);
        assert_eq!(plan.launch.program, "gamemoderun");
        assert_eq!(
            plan.launch.env.get("WINEPREFIX").map(String::as_str),
            Some("/steam/compatdata/1245620/pfx")
        );
        // Must not leak umu-run env vars during Steam compat launches.
        assert!(!plan.launch.env.contains_key("PROTONPATH"));
        assert!(!plan.launch.env.contains_key("GAMEID"));
        assert_eq!(plan.launch.companions.len(), 1);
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

    #[test]
    fn native_runner_treats_destroy_verb_as_noop() {
        let mut config = Config::default();
        config.games.insert(
            "cs2".into(),
            GameConfig {
                steam_app_id: Some(730),
                runner: Some("native".into()),
                ..GameConfig::default()
            },
        );
        let req = SteamCompatRequest {
            verb: "destroy".into(),
            steam_app_id: Some(730),
            ..SteamCompatRequest::default()
        };
        let plan = build_steam_compat_plan(&config, &req).unwrap();
        assert!(plan.is_noop);
    }

    #[test]
    fn non_launch_proton_verbs_still_use_sniper_and_wineprefix() {
        let mut config = Config {
            default_runner: Some("ge".into()),
            ..Config::default()
        };
        config.runners.insert(
            "ge".into(),
            RunnerConfig {
                path: "/nix/store/proton-ge".into(),
                description: None,
            },
        );
        let req = SteamCompatRequest {
            verb: "runinprefix".into(),
            command: vec!["cmd".into(), "/c".into(), "echo".into()],
            compat_data_path: Some("/steam/compatdata/123".into()),
            sniper_run_bin: Some("/steam/sniper/run".into()),
            ..SteamCompatRequest::default()
        };
        let plan = build_steam_compat_plan(&config, &req).unwrap();
        assert_eq!(plan.launch.program, "/steam/sniper/run");
        assert_eq!(
            plan.launch.args,
            vec![
                "--",
                "/nix/store/proton-ge/proton",
                "runinprefix",
                "cmd",
                "/c",
                "echo"
            ]
        );
        assert_eq!(
            plan.launch.env.get("WINEPREFIX").map(String::as_str),
            Some("/steam/compatdata/123/pfx")
        );
    }
}
