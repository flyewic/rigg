//! Profile resolution, provenance tracking, and deterministic launch pipeline planning.

use std::collections::BTreeMap;
use std::fmt;

use thiserror::Error;

use crate::config::{CompanionConfig, Config, GameConfig, GamescopeConfig, Profile};
use crate::saves::{PlannedSaveMount, append_pressure_vessel_rw, plan_save_mounts};

/// Errors produced while planning a launch.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum PlanError {
    /// No target command was provided.
    #[error("no command specified to launch")]
    EmptyCommand,
    /// A profile requested on the CLI does not exist.
    #[error("unknown profile `{0}`")]
    UnknownProfile(String),
    /// A game requested via `--game` does not exist.
    #[error("unknown game `{0}`")]
    UnknownGame(String),
    /// Direct launch was requested for a game that has no `exe` configured.
    #[error("game `{0}` has no `exe` configured for direct launch")]
    MissingGameExe(String),
    /// A game references a runner that does not exist in `config.runners`.
    #[error("unknown runner `{0}`")]
    UnknownRunner(String),
}

/// Identifies which configuration layer supplied a resolved setting.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SettingSource {
    /// Host display default from `config.display`.
    HostDisplay,
    /// Named profile from `config.profiles`.
    Profile(String),
    /// Inline override from `config.games.<name>`.
    Game(String),
    /// Named runner from `config.runners`.
    Runner(String),
    /// Named companion from `config.games.<name>.companions`.
    Companion(String),
    /// Command-line flag (`--env`, `+profile`, etc.).
    Cli,
    /// Implicit setting derived by a wrapper (e.g. `ENABLE_HDR_WSI=1` for HDR gamescope).
    Derived(String),
}

impl fmt::Display for SettingSource {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::HostDisplay => write!(f, "host display"),
            Self::Profile(name) => write!(f, "profile:{name}"),
            Self::Game(name) => write!(f, "game:{name}"),
            Self::Runner(name) => write!(f, "runner:{name}"),
            Self::Companion(name) => write!(f, "companion:{name}"),
            Self::Cli => write!(f, "cli"),
            Self::Derived(reason) => write!(f, "derived:{reason}"),
        }
    }
}

/// Records where a resolved setting came from for `rigg explain`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProvenanceEntry {
    /// Setting key (e.g. `gamemode`, `gamescope.width`, `env.ENABLE_HDR_WSI`).
    pub key: String,
    /// Resolved value formatted for display.
    pub value: String,
    /// Source layer that determined the final value.
    pub source: SettingSource,
}

/// Controls whether `rigg exec` runs a target inside the game's Wine/Proton prefix or natively.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ExecMode {
    /// Use `umu-run` if the target is a Windows executable (`.exe`/`.bat`/`.msi`).
    #[default]
    Auto,
    /// Force execution inside the game's Wine/Proton prefix via `umu-run`.
    InPrefix,
    /// Force native Linux execution with the game's resolved environment.
    Native,
}

/// Controls how [`build_launch_plan`] interprets `command` and runners.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum LaunchMode {
    /// Standard CLI wrap or direct-mode launch (shorthand `rigg <game>` allowed).
    #[default]
    Standard,
    /// Explicit command after `--` (never treats `command[0]` as a direct-mode game shorthand).
    ExplicitCommand,
    /// Internal mode used by `steam_compat` (skips `umu-run` injection and re-matching).
    SteamCompat,
}

/// Inputs required to build a [`LaunchPlan`] without performing I/O.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PlanRequest {
    /// Target command and arguments (e.g. Steam's `%command%`).
    pub command: Vec<String>,
    /// Explicit `--game <name>` selection, bypassing auto-match.
    pub explicit_game: Option<String>,
    /// Profiles explicitly added on the CLI (`+profile`).
    pub add_profiles: Vec<String>,
    /// Profiles explicitly removed on the CLI (`-profile`).
    pub remove_profiles: Vec<String>,
    /// Extra environment variables passed on the CLI (`--env K=V`).
    pub extra_env: BTreeMap<String, String>,
    /// `SteamAppId` observed in the caller's environment, if any.
    pub steam_app_id: Option<u64>,
    /// Optional unit suffix (e.g. PID) for deterministic `systemd-run --unit` naming.
    pub scope_id: Option<String>,
    /// Optional base directory used for default `WINEPREFIX` paths (`<dir>/<game>`).
    pub default_prefix_dir: Option<String>,
    /// Optional base directory used for external savegame storage when `config.saves_dir` is unset.
    pub default_saves_dir: Option<String>,
    /// Controls shorthand resolution and `umu-run` injection.
    pub launch_mode: LaunchMode,
    /// Optional explicit name used for the systemd scope slug instead of `command[0]`.
    pub scope_name_override: Option<String>,
}

/// A resolved companion process to launch alongside the main game.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedCompanion {
    /// Companion name from `game.companions`.
    pub name: String,
    /// Outer program to spawn (`umu-run` when in-prefix, or the companion's `exe` directly).
    pub program: String,
    /// Arguments passed to [`PlannedCompanion::program`].
    pub args: Vec<String>,
    /// Optional working directory for the companion process.
    pub working_dir: Option<String>,
    /// Environment variables for the companion (includes `WINEPREFIX`, `PROTONPATH`, `GAMEID`).
    pub env: BTreeMap<String, String>,
    /// Environment variables to unset.
    pub unset_env: Vec<String>,
    /// Delay in milliseconds after the main game starts before spawning.
    pub delay_ms: u64,
    /// Whether to terminate the companion when the main game exits.
    pub kill_on_exit: bool,
}

/// Complete, ready-to-execute launch plan assembled by `rigg-core`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaunchPlan {
    /// Final outer program to execute.
    pub program: String,
    /// Arguments passed to [`LaunchPlan::program`].
    pub args: Vec<String>,
    /// Optional working directory for the launched process.
    pub working_dir: Option<String>,
    /// Environment variables to set for the child process.
    pub env: BTreeMap<String, String>,
    /// Environment variables to unset for the child process.
    pub unset_env: Vec<String>,
    /// Shell commands to run before launching the game.
    pub pre_hooks: Vec<String>,
    /// Shell commands to run after the game exits.
    pub post_hooks: Vec<String>,
    /// Winetricks dependency verbs resolved from active profiles and game overrides.
    pub deps: Vec<String>,
    /// Auto-start companion processes launched alongside the main game.
    pub companions: Vec<PlannedCompanion>,
    /// External savegame symlinks to ensure before launch.
    pub save_mounts: Vec<PlannedSaveMount>,
    /// Whether to run `ludusavi backup` automatically after the game exits.
    pub save_backup: bool,
    /// Game title passed to `ludusavi` for backup/restore.
    pub ludusavi_name: Option<String>,
    /// Matched game key from `config.games`, if any.
    pub matched_game: Option<String>,
    /// Derived human/executable label used for systemd scope naming and run logs.
    pub scope_label: String,
    /// Final ordered list of active profile names.
    pub active_profiles: Vec<String>,
    /// Provenance entries for `rigg explain`.
    pub provenance: Vec<ProvenanceEntry>,
}

/// Resolves profiles, game overrides, and wrapper pipeline into a [`LaunchPlan`].
///
/// Wrapper ordering is fixed so tools never conflict:
/// `systemd-run --user --scope` -> `gamemoderun` -> `gamescope` -> `mangohud` -> `umu-run` -> target command.
///
/// # Errors
///
/// Returns [`PlanError`] if no command was provided or an explicit game/profile/runner does not exist.
pub fn build_launch_plan(config: &Config, req: &PlanRequest) -> Result<LaunchPlan, PlanError> {
    let (matched_game, mut command_line, is_direct_mode) = resolve_target(config, req)?;
    let target_program = command_line
        .first()
        .cloned()
        .ok_or(PlanError::EmptyCommand)?;

    let active_profiles = resolve_profile_list(config, req, matched_game.as_deref())?;

    let mut provenance: BTreeMap<String, ProvenanceEntry> = BTreeMap::new();
    let mut effective = Profile::default();

    for profile_name in &active_profiles {
        let Some(profile) = config.profiles.get(profile_name) else {
            return Err(PlanError::UnknownProfile(profile_name.clone()));
        };
        apply_profile(
            &mut effective,
            profile,
            &SettingSource::Profile(profile_name.clone()),
            &mut provenance,
        );
    }

    let (working_dir, next_cmd) = apply_game_or_adhoc(
        config,
        req,
        matched_game.as_deref(),
        &target_program,
        &mut effective,
        command_line,
        is_direct_mode,
        &mut provenance,
    )?;
    command_line = next_cmd;

    for (key, value) in &req.extra_env {
        set_env_with_provenance(
            &mut effective,
            key,
            value,
            SettingSource::Cli,
            &mut provenance,
        );
    }

    let (save_mounts, save_backup, ludusavi_name) = resolve_save_settings(
        config,
        req.default_saves_dir.as_deref(),
        matched_game.as_deref(),
        &mut effective,
        &mut provenance,
    );

    let companions = matched_game
        .as_deref()
        .and_then(|name| config.games.get(name))
        .map_or_default(|game| plan_auto_companions(config, game, &effective));

    let scope_label = req
        .scope_name_override
        .as_deref()
        .or(matched_game.as_deref())
        .unwrap_or_else(|| {
            basename(extract_steam_wrapped_exe(&req.command).unwrap_or(&target_program))
        })
        .to_owned();

    command_line = wrap_pipeline(
        config,
        &mut effective,
        command_line,
        &scope_label,
        req.scope_id.as_deref(),
        &mut provenance,
    );

    let mut iter = command_line.into_iter();
    let Some(program) = iter.next() else {
        return Err(PlanError::EmptyCommand);
    };
    let args: Vec<String> = iter.collect();

    Ok(LaunchPlan {
        program,
        args,
        working_dir,
        env: effective.env,
        unset_env: effective.unset_env,
        pre_hooks: effective.pre_hooks,
        post_hooks: effective.post_hooks,
        deps: effective.deps,
        companions,
        save_mounts,
        save_backup,
        ludusavi_name,
        matched_game,
        scope_label,
        active_profiles,
        provenance: provenance.into_values().collect(),
    })
}

/// Builds a [`LaunchPlan`] for spawning an app (trainer, mod manager, installer, or named companion)
/// inside a game's resolved Wine/Proton prefix & environment without wrapping in `gamescope`/`mangohud`.
///
/// # Errors
///
/// Returns [`PlanError`] if `game` does not exist, `target` is empty, or a referenced profile/runner is unknown.
pub fn build_exec_plan(
    config: &Config,
    req: &PlanRequest,
    game_name: &str,
    target: &str,
    extra_args: &[String],
    mode: ExecMode,
) -> Result<LaunchPlan, PlanError> {
    if target.trim().is_empty() {
        return Err(PlanError::EmptyCommand);
    }
    let Some(game) = config.games.get(game_name) else {
        return Err(PlanError::UnknownGame(game_name.to_owned()));
    };

    let active_profiles = resolve_profile_list(config, req, Some(game_name))?;
    let mut provenance: BTreeMap<String, ProvenanceEntry> = BTreeMap::new();
    let mut effective = Profile::default();

    for profile_name in &active_profiles {
        let Some(profile) = config.profiles.get(profile_name) else {
            return Err(PlanError::UnknownProfile(profile_name.clone()));
        };
        apply_profile(
            &mut effective,
            profile,
            &SettingSource::Profile(profile_name.clone()),
            &mut provenance,
        );
    }

    apply_profile(
        &mut effective,
        &game.overrides,
        &SettingSource::Game(game_name.to_owned()),
        &mut provenance,
    );

    let (exe, mut cmd_args, working_dir, in_prefix) = resolve_exec_target(
        game,
        target,
        extra_args,
        mode,
        &mut effective,
        &mut provenance,
    )?;

    if in_prefix {
        apply_exec_umu_env(
            config,
            req,
            game_name,
            game,
            &mut effective,
            &mut provenance,
        )?;
        apply_exec_save_rw(config, req, game, &mut effective, &mut provenance);
    } else if let Some(prefix) = &game.prefix {
        set_env_with_provenance(
            &mut effective,
            "WINEPREFIX",
            prefix,
            SettingSource::Game(game_name.to_owned()),
            &mut provenance,
        );
    }

    for (key, value) in &req.extra_env {
        set_env_with_provenance(
            &mut effective,
            key,
            value,
            SettingSource::Cli,
            &mut provenance,
        );
    }

    let (program, args) = if in_prefix {
        let mut umu_args = vec![exe];
        umu_args.extend(cmd_args);
        (config.tools.umu_run_bin().to_owned(), umu_args)
    } else {
        (exe, std::mem::take(&mut cmd_args))
    };

    Ok(LaunchPlan {
        program,
        args,
        working_dir,
        env: effective.env,
        unset_env: effective.unset_env,
        pre_hooks: Vec::new(),
        post_hooks: Vec::new(),
        deps: effective.deps,
        companions: Vec::new(),
        save_mounts: Vec::new(),
        save_backup: false,
        ludusavi_name: None,
        matched_game: Some(game_name.to_owned()),
        scope_label: game_name.to_owned(),
        active_profiles,
        provenance: provenance.into_values().collect(),
    })
}

fn apply_exec_save_rw(
    config: &Config,
    req: &PlanRequest,
    game: &GameConfig,
    effective: &mut Profile,
    provenance: &mut BTreeMap<String, ProvenanceEntry>,
) {
    if game.saves_slice().is_empty() {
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
    let joined = append_pressure_vessel_rw(&mut effective.env, saves_dir);
    effective
        .unset_env
        .retain(|k| k != "PRESSURE_VESSEL_FILESYSTEMS_RW");
    provenance.insert(
        "env.PRESSURE_VESSEL_FILESYSTEMS_RW".to_owned(),
        ProvenanceEntry {
            key: "env.PRESSURE_VESSEL_FILESYSTEMS_RW".to_owned(),
            value: joined,
            source: SettingSource::Derived("saves".to_owned()),
        },
    );
}

fn resolve_exec_target(
    game: &GameConfig,
    target: &str,
    extra_args: &[String],
    mode: ExecMode,
    effective: &mut Profile,
    provenance: &mut BTreeMap<String, ProvenanceEntry>,
) -> Result<(String, Vec<String>, Option<String>, bool), PlanError> {
    if let Some(companion) = game.companions.get(target) {
        let Some(comp_exe) = companion.exe.as_deref().filter(|s| !s.trim().is_empty()) else {
            return Err(PlanError::EmptyCommand);
        };
        for (key, value) in &companion.env {
            set_env_with_provenance(
                effective,
                key,
                value,
                SettingSource::Companion(target.to_owned()),
                provenance,
            );
        }
        let mut args = companion.args_slice().to_vec();
        args.extend(extra_args.iter().cloned());
        let dir = companion
            .working_dir
            .clone()
            .or_else(|| parent_dir(comp_exe));
        let use_prefix = resolve_in_prefix(mode, companion.in_prefix, comp_exe, game);
        return Ok((comp_exe.to_owned(), args, dir, use_prefix));
    }

    let dir = parent_dir(target);
    let use_prefix = resolve_in_prefix(mode, None, target, game);
    Ok((target.to_owned(), extra_args.to_vec(), dir, use_prefix))
}

fn apply_exec_umu_env(
    config: &Config,
    req: &PlanRequest,
    game_name: &str,
    game: &GameConfig,
    effective: &mut Profile,
    provenance: &mut BTreeMap<String, ProvenanceEntry>,
) -> Result<(), PlanError> {
    let runner_spec = game
        .runner
        .as_deref()
        .filter(|r| *r != "native")
        .or_else(|| config.default_runner.as_deref().filter(|r| *r != "native"));

    if let Some(spec) = runner_spec {
        let (path, source) = resolve_runner_path(config, game_name, spec)?;
        set_env_with_provenance(effective, "PROTONPATH", &path, source, provenance);
    }

    apply_prefix_env(req, game_name, game, effective, provenance);

    let game_id = game.umu_id.as_deref().unwrap_or("umu-default");
    let source = if game.umu_id.is_some() {
        SettingSource::Game(game_name.to_owned())
    } else {
        SettingSource::Derived("umu-run".to_owned())
    };
    set_env_with_provenance(effective, "GAMEID", game_id, source, provenance);
    Ok(())
}

fn plan_auto_companions(
    config: &Config,
    game: &GameConfig,
    effective: &Profile,
) -> Vec<PlannedCompanion> {
    let mut out = Vec::new();
    for (name, companion) in &game.companions {
        if !companion.auto_start_enabled() {
            continue;
        }
        if let Some(planned) = plan_companion(config, game, effective, name, companion) {
            out.push(planned);
        }
    }
    out
}

fn plan_companion(
    config: &Config,
    game: &GameConfig,
    effective: &Profile,
    name: &str,
    companion: &CompanionConfig,
) -> Option<PlannedCompanion> {
    let comp_exe = companion.exe.as_deref().filter(|s| !s.trim().is_empty())?;
    let mut env = effective.env.clone();
    let mut unset_env = effective.unset_env.clone();
    for (key, value) in &companion.env {
        env.insert(key.clone(), value.clone());
        unset_env.retain(|existing| existing != key);
    }

    let in_prefix = resolve_in_prefix(ExecMode::Auto, companion.in_prefix, comp_exe, game);
    let (program, args) = if in_prefix {
        let mut umu_args = vec![comp_exe.to_owned()];
        umu_args.extend(companion.args_slice().iter().cloned());
        (config.tools.umu_run_bin().to_owned(), umu_args)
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
        unset_env,
        delay_ms: companion.delay_ms_value(),
        kill_on_exit: companion.kill_on_exit_enabled(),
    })
}

fn resolve_in_prefix(
    mode: ExecMode,
    companion_in_prefix: Option<bool>,
    exe: &str,
    game: &GameConfig,
) -> bool {
    match mode {
        ExecMode::InPrefix => true,
        ExecMode::Native => false,
        ExecMode::Auto => companion_in_prefix.unwrap_or_else(|| {
            if game.runner.as_deref() == Some("native") {
                return false;
            }
            is_windows_executable(exe)
        }),
    }
}

pub(crate) fn is_windows_executable(exe: &str) -> bool {
    std::path::Path::new(exe).extension().is_some_and(|ext| {
        ext.eq_ignore_ascii_case("exe")
            || ext.eq_ignore_ascii_case("bat")
            || ext.eq_ignore_ascii_case("msi")
    })
}

fn resolve_target(
    config: &Config,
    req: &PlanRequest,
) -> Result<(Option<String>, Vec<String>, bool), PlanError> {
    if req.command.is_empty() {
        let Some(game_name) = &req.explicit_game else {
            return Err(PlanError::EmptyCommand);
        };
        let Some(game) = config.games.get(game_name) else {
            return Err(PlanError::UnknownGame(game_name.clone()));
        };
        let Some(exe) = &game.exe else {
            return Err(PlanError::MissingGameExe(game_name.clone()));
        };
        let mut cmd = vec![exe.clone()];
        cmd.extend(game.args_slice().iter().cloned());
        return Ok((Some(game_name.clone()), cmd, true));
    }

    // Direct-mode shorthand: `rigg <game> [extra_args...]` (only when not after `--` or Steam).
    if req.launch_mode == LaunchMode::Standard
        && req.explicit_game.is_none()
        && req.steam_app_id.is_none()
        && let Some(first) = req.command.first()
        && !first.contains('/')
        && let Some(game) = config.games.get(first)
    {
        let Some(exe) = &game.exe else {
            return Err(PlanError::MissingGameExe(first.clone()));
        };
        let mut cmd = vec![exe.clone()];
        cmd.extend(game.args_slice().iter().cloned());
        cmd.extend(req.command.get(1..).unwrap_or(&[]).iter().cloned());
        return Ok((Some(first.clone()), cmd, true));
    }

    if req.launch_mode == LaunchMode::SteamCompat {
        return Ok((req.explicit_game.clone(), req.command.clone(), false));
    }

    let matched = match_game(config, req)?;
    Ok((matched, req.command.clone(), false))
}

#[expect(
    clippy::too_many_arguments,
    reason = "pure helper keeping build_launch_plan readable"
)]
#[expect(
    clippy::fn_params_excessive_bools,
    reason = "single mode flag distinguishes direct vs wrapped invocation"
)]
fn apply_umu_runner(
    config: &Config,
    req: &PlanRequest,
    game_name: &str,
    game: &GameConfig,
    effective: &mut Profile,
    mut command_line: Vec<String>,
    is_direct_mode: bool,
    provenance: &mut BTreeMap<String, ProvenanceEntry>,
) -> Result<Vec<String>, PlanError> {
    if game.runner.as_deref() == Some("native") {
        return Ok(command_line);
    }

    let uses_umu = game.runner.is_some() || game.umu_id.is_some();
    if !uses_umu {
        if let Some(prefix) = &game.prefix {
            set_env_with_provenance(
                effective,
                "WINEPREFIX",
                prefix,
                SettingSource::Game(game_name.to_owned()),
                provenance,
            );
        }
        return Ok(command_line);
    }

    if let Some(runner_spec) = &game.runner {
        let (path, source) = resolve_runner_path(config, game_name, runner_spec)?;
        set_env_with_provenance(effective, "PROTONPATH", &path, source, provenance);
    }

    apply_prefix_env(req, game_name, game, effective, provenance);

    let game_id = game.umu_id.as_deref().unwrap_or("umu-default");
    let game_id_source = if game.umu_id.is_some() {
        SettingSource::Game(game_name.to_owned())
    } else {
        SettingSource::Derived("umu-run".to_owned())
    };
    set_env_with_provenance(effective, "GAMEID", game_id, game_id_source, provenance);

    if is_direct_mode {
        let mut wrapped = vec![config.tools.umu_run_bin().to_owned()];
        wrapped.extend(command_line);
        command_line = wrapped;
    }

    Ok(command_line)
}

fn resolve_runner_path(
    config: &Config,
    game_name: &str,
    runner_spec: &str,
) -> Result<(String, SettingSource), PlanError> {
    if runner_spec.starts_with('/') {
        return Ok((
            runner_spec.to_owned(),
            SettingSource::Game(game_name.to_owned()),
        ));
    }
    let Some(runner) = config.runners.get(runner_spec) else {
        return Err(PlanError::UnknownRunner(runner_spec.to_owned()));
    };
    Ok((
        runner.path.clone(),
        SettingSource::Runner(runner_spec.to_owned()),
    ))
}

fn apply_prefix_env(
    req: &PlanRequest,
    game_name: &str,
    game: &GameConfig,
    effective: &mut Profile,
    provenance: &mut BTreeMap<String, ProvenanceEntry>,
) {
    if let Some(prefix) = &game.prefix {
        set_env_with_provenance(
            effective,
            "WINEPREFIX",
            prefix,
            SettingSource::Game(game_name.to_owned()),
            provenance,
        );
    } else if let Some(base_dir) = &req.default_prefix_dir {
        let trimmed = base_dir.trim_end_matches('/');
        if !trimmed.is_empty() {
            let slug = sanitize_unit_slug(game_name);
            let default_prefix = format!("{trimmed}/{slug}");
            set_env_with_provenance(
                effective,
                "WINEPREFIX",
                &default_prefix,
                SettingSource::Derived("default_prefix_dir".to_owned()),
                provenance,
            );
        }
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "pure helper keeping build_launch_plan readable"
)]
#[expect(
    clippy::fn_params_excessive_bools,
    reason = "single mode flag distinguishes direct vs wrapped invocation"
)]
fn apply_game_or_adhoc(
    config: &Config,
    req: &PlanRequest,
    matched_game: Option<&str>,
    target_program: &str,
    effective: &mut Profile,
    command_line: Vec<String>,
    is_direct_mode: bool,
    provenance: &mut BTreeMap<String, ProvenanceEntry>,
) -> Result<(Option<String>, Vec<String>), PlanError> {
    if let Some(game_name) = matched_game
        && let Some(game) = config.games.get(game_name)
    {
        return apply_matched_game(
            config,
            req,
            game_name,
            game,
            effective,
            command_line,
            is_direct_mode,
            provenance,
        );
    }
    if req.launch_mode != LaunchMode::SteamCompat && is_windows_executable(target_program) {
        return apply_adhoc_windows_exe(
            config,
            req,
            target_program,
            effective,
            command_line,
            provenance,
        );
    }
    Ok((None, command_line))
}

#[expect(
    clippy::too_many_arguments,
    reason = "pure helper keeping build_launch_plan readable"
)]
#[expect(
    clippy::fn_params_excessive_bools,
    reason = "single mode flag distinguishes direct vs wrapped invocation"
)]
fn apply_matched_game(
    config: &Config,
    req: &PlanRequest,
    game_name: &str,
    game: &GameConfig,
    effective: &mut Profile,
    mut command_line: Vec<String>,
    is_direct_mode: bool,
    provenance: &mut BTreeMap<String, ProvenanceEntry>,
) -> Result<(Option<String>, Vec<String>), PlanError> {
    apply_profile(
        effective,
        &game.overrides,
        &SettingSource::Game(game_name.to_owned()),
        provenance,
    );
    let working_dir = game.working_dir.clone().or_else(|| {
        if is_direct_mode {
            game.exe.as_deref().and_then(parent_dir)
        } else {
            None
        }
    });
    if req.launch_mode != LaunchMode::SteamCompat {
        command_line = apply_umu_runner(
            config,
            req,
            game_name,
            game,
            effective,
            command_line,
            is_direct_mode,
            provenance,
        )?;
    }
    Ok((working_dir, command_line))
}

fn apply_adhoc_windows_exe(
    config: &Config,
    req: &PlanRequest,
    target_program: &str,
    effective: &mut Profile,
    command_line: Vec<String>,
    provenance: &mut BTreeMap<String, ProvenanceEntry>,
) -> Result<(Option<String>, Vec<String>), PlanError> {
    if config.default_runner.as_deref() == Some("native")
        && !effective.env.contains_key("PROTONPATH")
        && !req.extra_env.contains_key("PROTONPATH")
    {
        return Ok((parent_dir(target_program), command_line));
    }

    if !effective.env.contains_key("PROTONPATH") && !req.extra_env.contains_key("PROTONPATH") {
        let runner_spec = config
            .default_runner
            .as_deref()
            .filter(|r| *r != "native")
            .or_else(|| {
                if config.runners.len() == 1 {
                    config.runners.keys().next().map(String::as_str)
                } else {
                    None
                }
            });
        if let Some(spec) = runner_spec {
            let (path, source) = resolve_runner_path(config, "default", spec)?;
            set_env_with_provenance(effective, "PROTONPATH", &path, source, provenance);
        }
    }

    if !effective.env.contains_key("WINEPREFIX")
        && !req.extra_env.contains_key("WINEPREFIX")
        && let Some(base_dir) = &req.default_prefix_dir
    {
        let trimmed = base_dir.trim_end_matches('/');
        if !trimmed.is_empty() {
            let default_prefix = format!("{trimmed}/default");
            set_env_with_provenance(
                effective,
                "WINEPREFIX",
                &default_prefix,
                SettingSource::Derived("default_prefix".to_owned()),
                provenance,
            );
        }
    }

    if !effective.env.contains_key("GAMEID") && !req.extra_env.contains_key("GAMEID") {
        set_env_with_provenance(
            effective,
            "GAMEID",
            "umu-default",
            SettingSource::Derived("umu-run".to_owned()),
            provenance,
        );
    }

    let mut wrapped = vec![config.tools.umu_run_bin().to_owned()];
    wrapped.extend(command_line);
    Ok((parent_dir(target_program), wrapped))
}

fn resolve_save_settings(
    config: &Config,
    default_saves_dir: Option<&str>,
    matched_game: Option<&str>,
    effective: &mut Profile,
    provenance: &mut BTreeMap<String, ProvenanceEntry>,
) -> (Vec<PlannedSaveMount>, bool, Option<String>) {
    let Some(game_name) = matched_game else {
        return (Vec::new(), false, None);
    };
    let Some(game) = config.games.get(game_name) else {
        return (Vec::new(), false, None);
    };

    let save_backup = game.save_backup.unwrap_or(false);
    let ludusavi_name = game
        .ludusavi_name
        .clone()
        .or_else(|| Some(game_name.to_owned()));

    let effective_saves_dir = config
        .saves_dir
        .as_deref()
        .or(default_saves_dir)
        .filter(|dir| !dir.trim().is_empty());

    let Some(saves_dir) = effective_saves_dir else {
        return (Vec::new(), save_backup, ludusavi_name);
    };
    let Some(wineprefix) = effective.env.get("WINEPREFIX").cloned() else {
        return (Vec::new(), save_backup, ludusavi_name);
    };
    let saves = game.saves_slice();
    if saves.is_empty() {
        return (Vec::new(), save_backup, ludusavi_name);
    }

    let mounts = plan_save_mounts(saves_dir, game_name, &wineprefix, saves);
    if !mounts.is_empty() {
        let joined = append_pressure_vessel_rw(&mut effective.env, saves_dir);
        effective
            .unset_env
            .retain(|k| k != "PRESSURE_VESSEL_FILESYSTEMS_RW");
        provenance.insert(
            "env.PRESSURE_VESSEL_FILESYSTEMS_RW".to_owned(),
            ProvenanceEntry {
                key: "env.PRESSURE_VESSEL_FILESYSTEMS_RW".to_owned(),
                value: joined,
                source: SettingSource::Derived("saves".to_owned()),
            },
        );
    }

    (mounts, save_backup, ludusavi_name)
}

pub(crate) fn parent_dir(path: &str) -> Option<String> {
    if !path.starts_with('/') {
        return None;
    }
    let (dir, _) = path.rsplit_once('/')?;
    if dir.is_empty() {
        Some("/".to_owned())
    } else {
        Some(dir.to_owned())
    }
}

fn extract_steam_wrapped_exe(command: &[String]) -> Option<&str> {
    let first = command.first()?;
    let first_base = basename(first);
    let is_steam_wrapper = matches!(
        first_base,
        "reaper" | "steam-launch-wrapper" | "_v2-entry-point"
    );
    if !is_steam_wrapper {
        return Some(first.as_str());
    }
    if let Some(pos) = command.iter().rposition(|arg| arg == "--")
        && let Some(exe) = command.get(pos + 1)
    {
        return Some(exe.as_str());
    }
    Some(first.as_str())
}

fn match_game(config: &Config, req: &PlanRequest) -> Result<Option<String>, PlanError> {
    if let Some(explicit) = &req.explicit_game {
        if config.games.contains_key(explicit) {
            return Ok(Some(explicit.clone()));
        }
        return Err(PlanError::UnknownGame(explicit.clone()));
    }

    if let Some(app_id) = req.steam_app_id {
        for (name, game) in &config.games {
            if game.steam_app_id == Some(app_id) {
                return Ok(Some(name.clone()));
            }
        }
    }

    let Some(target) = extract_steam_wrapped_exe(&req.command) else {
        return Ok(None);
    };
    let exe_lower = basename(target).to_ascii_lowercase();
    for (name, game) in &config.games {
        if let Some(needle) = &game.match_exe
            && !needle.is_empty()
            && exe_lower.contains(&needle.to_ascii_lowercase())
        {
            return Ok(Some(name.clone()));
        }
    }

    Ok(None)
}

fn resolve_profile_list(
    config: &Config,
    req: &PlanRequest,
    matched_game: Option<&str>,
) -> Result<Vec<String>, PlanError> {
    for name in &req.add_profiles {
        if !config.profiles.contains_key(name) {
            return Err(PlanError::UnknownProfile(name.clone()));
        }
    }
    for name in &req.remove_profiles {
        if !config.profiles.contains_key(name) {
            return Err(PlanError::UnknownProfile(name.clone()));
        }
    }

    let mut ordered = Vec::new();
    for name in config.default_profiles_slice() {
        push_unique(&mut ordered, name);
    }
    if let Some(game_name) = matched_game
        && let Some(game) = config.games.get(game_name)
    {
        for name in game.profiles_slice() {
            push_unique(&mut ordered, name);
        }
    }
    for name in &req.add_profiles {
        push_unique(&mut ordered, name);
    }

    ordered.retain(|name| !req.remove_profiles.contains(name));
    Ok(ordered)
}

fn push_unique(list: &mut Vec<String>, item: &str) {
    if !list.iter().any(|existing| existing == item) {
        list.push(item.to_owned());
    }
}

fn set_env_with_provenance(
    target: &mut Profile,
    key: &str,
    value: &str,
    source: SettingSource,
    provenance: &mut BTreeMap<String, ProvenanceEntry>,
) {
    target.env.insert(key.to_owned(), value.to_owned());
    target.unset_env.retain(|existing| existing != key);
    provenance.remove(&format!("unset_env.{key}"));
    record(provenance, format!("env.{key}"), value.to_owned(), source);
}

fn apply_profile(
    target: &mut Profile,
    layer: &Profile,
    source: &SettingSource,
    provenance: &mut BTreeMap<String, ProvenanceEntry>,
) {
    for (key, value) in &layer.env {
        set_env_with_provenance(target, key, value, source.clone(), provenance);
    }

    for key in &layer.unset_env {
        if !target.unset_env.contains(key) {
            target.unset_env.push(key.clone());
        }
        target.env.remove(key);
        provenance.remove(&format!("env.{key}"));
        record(
            provenance,
            format!("unset_env.{key}"),
            "unset".to_owned(),
            source.clone(),
        );
    }

    if let Some(val) = layer.systemd_scope {
        target.systemd_scope = Some(val);
        record(
            provenance,
            "systemd_scope".to_owned(),
            val.to_string(),
            source.clone(),
        );
    }
    if let Some(val) = layer.gamemode {
        target.gamemode = Some(val);
        record(
            provenance,
            "gamemode".to_owned(),
            val.to_string(),
            source.clone(),
        );
    }
    if let Some(val) = layer.mangohud {
        target.mangohud = Some(val);
        record(
            provenance,
            "mangohud".to_owned(),
            val.to_string(),
            source.clone(),
        );
    }
    if let Some(cfg) = &layer.mangohud_config {
        target.mangohud_config = Some(cfg.clone());
        record(
            provenance,
            "mangohud_config".to_owned(),
            cfg.clone(),
            source.clone(),
        );
    }

    if let Some(gs) = &layer.gamescope {
        record_gamescope_provenance(gs, source, provenance);
        target.gamescope = Some(match &target.gamescope {
            Some(existing) => existing.merge(gs),
            None => gs.clone(),
        });
    }

    for verb in &layer.deps {
        if !target.deps.contains(verb) {
            target.deps.push(verb.clone());
        }
        record(
            provenance,
            format!("deps.{verb}"),
            "required".to_owned(),
            source.clone(),
        );
    }

    for hook in &layer.pre_hooks {
        if !target.pre_hooks.contains(hook) {
            target.pre_hooks.push(hook.clone());
        }
    }
    for hook in &layer.post_hooks {
        if !target.post_hooks.contains(hook) {
            target.post_hooks.push(hook.clone());
        }
    }
}

fn wrap_pipeline(
    config: &Config,
    effective: &mut Profile,
    mut argv: Vec<String>,
    scope_label: &str,
    scope_id: Option<&str>,
    provenance: &mut BTreeMap<String, ProvenanceEntry>,
) -> Vec<String> {
    if effective.mangohud == Some(true) {
        if let Some(cfg) = effective.mangohud_config.clone()
            && !effective.env.contains_key("MANGOHUD_CONFIG")
        {
            set_env_with_provenance(
                effective,
                "MANGOHUD_CONFIG",
                &cfg,
                SettingSource::Derived("mangohud_config".to_owned()),
                provenance,
            );
        }
        let mut wrapped = vec![config.tools.mangohud_bin().to_owned()];
        wrapped.extend(argv);
        argv = wrapped;
    }

    if let Some(gs) = effective.gamescope.clone()
        && gs.enabled == Some(true)
    {
        let mut gs_cmd = build_gamescope_argv(config, &gs, effective, provenance);
        gs_cmd.push("--".to_owned());
        gs_cmd.extend(argv);
        argv = gs_cmd;
    }

    if effective.gamemode == Some(true) {
        let mut wrapped = vec![config.tools.gamemoderun_bin().to_owned()];
        wrapped.extend(argv);
        argv = wrapped;
    }

    if effective.systemd_scope == Some(true) {
        let slug = sanitize_unit_slug(scope_label);
        let unit = match scope_id {
            Some(id) if !id.is_empty() => format!("rigg-{slug}-{id}.scope"),
            _ => format!("rigg-{slug}.scope"),
        };
        let mut wrapped = vec![
            config.tools.systemd_run_bin().to_owned(),
            "--user".to_owned(),
            "--scope".to_owned(),
            "--quiet".to_owned(),
            "--collect".to_owned(),
            format!("--unit={unit}"),
            "--".to_owned(),
        ];
        wrapped.extend(argv);
        argv = wrapped;
    }

    argv
}

fn record_gamescope_provenance(
    gs: &GamescopeConfig,
    source: &SettingSource,
    provenance: &mut BTreeMap<String, ProvenanceEntry>,
) {
    if let Some(val) = gs.enabled {
        record(
            provenance,
            "gamescope.enabled".to_owned(),
            val.to_string(),
            source.clone(),
        );
    }
    if let Some(val) = gs.width {
        record(
            provenance,
            "gamescope.width".to_owned(),
            val.to_string(),
            source.clone(),
        );
    }
    if let Some(val) = gs.height {
        record(
            provenance,
            "gamescope.height".to_owned(),
            val.to_string(),
            source.clone(),
        );
    }
    if let Some(val) = gs.refresh {
        record(
            provenance,
            "gamescope.refresh".to_owned(),
            val.to_string(),
            source.clone(),
        );
    }
    if let Some(val) = gs.fullscreen {
        record(
            provenance,
            "gamescope.fullscreen".to_owned(),
            val.to_string(),
            source.clone(),
        );
    }
    if let Some(val) = gs.hdr {
        record(
            provenance,
            "gamescope.hdr".to_owned(),
            val.to_string(),
            source.clone(),
        );
    }
}

fn build_gamescope_argv(
    config: &Config,
    gs: &GamescopeConfig,
    effective: &mut Profile,
    provenance: &mut BTreeMap<String, ProvenanceEntry>,
) -> Vec<String> {
    let mut cmd = vec![config.tools.gamescope_bin().to_owned()];

    let width = gs.width.or(config.display.width);
    if gs.width.is_none()
        && let Some(val) = width
    {
        record(
            provenance,
            "gamescope.width".to_owned(),
            val.to_string(),
            SettingSource::HostDisplay,
        );
    }
    if let Some(val) = width {
        cmd.push("-W".to_owned());
        cmd.push(val.to_string());
    }

    let height = gs.height.or(config.display.height);
    if gs.height.is_none()
        && let Some(val) = height
    {
        record(
            provenance,
            "gamescope.height".to_owned(),
            val.to_string(),
            SettingSource::HostDisplay,
        );
    }
    if let Some(val) = height {
        cmd.push("-H".to_owned());
        cmd.push(val.to_string());
    }

    let refresh = gs.refresh.or(config.display.refresh);
    if gs.refresh.is_none()
        && let Some(val) = refresh
    {
        record(
            provenance,
            "gamescope.refresh".to_owned(),
            val.to_string(),
            SettingSource::HostDisplay,
        );
    }
    if let Some(val) = refresh {
        cmd.push("-r".to_owned());
        cmd.push(val.to_string());
    }

    if gs.fullscreen.unwrap_or(true) {
        cmd.push("-f".to_owned());
    }

    let hdr = gs.hdr.or(config.display.hdr).unwrap_or(false);
    if gs.hdr.is_none() && hdr {
        record(
            provenance,
            "gamescope.hdr".to_owned(),
            "true".to_owned(),
            SettingSource::HostDisplay,
        );
    }
    if hdr {
        cmd.push("--hdr-enabled".to_owned());
        if !effective.env.contains_key("ENABLE_HDR_WSI") {
            set_env_with_provenance(
                effective,
                "ENABLE_HDR_WSI",
                "1",
                SettingSource::Derived("gamescope.hdr".to_owned()),
                provenance,
            );
        }
    }

    cmd.extend(gs.extra_args.iter().cloned());
    cmd
}

fn record(
    provenance: &mut BTreeMap<String, ProvenanceEntry>,
    key: String,
    value: String,
    source: SettingSource,
) {
    provenance.insert(key.clone(), ProvenanceEntry { key, value, source });
}

pub(crate) fn basename(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

fn sanitize_unit_slug(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{DisplayConfig, GameConfig, RunnerConfig, ToolsConfig};

    fn sample_config() -> Config {
        let mut config = Config {
            tools: ToolsConfig {
                systemd_run: Some("/run/current-system/sw/bin/systemd-run".into()),
                gamemoderun: Some("/nix/store/gm/bin/gamemoderun".into()),
                gamescope: Some("/nix/store/gs/bin/gamescope".into()),
                mangohud: Some("/nix/store/mh/bin/mangohud".into()),
                umu_run: None,
                winetricks: None,
                fzf: None,
                ludusavi: None,
            },
            display: DisplayConfig {
                width: Some(3440),
                height: Some(1440),
                refresh: Some(165),
                hdr: Some(true),
            },
            default_profiles: Some(vec!["base".into()]),
            ..Config::default()
        };

        config.profiles.insert(
            "base".into(),
            Profile {
                systemd_scope: Some(true),
                gamemode: Some(true),
                mangohud: Some(true),
                mangohud_config: Some("fps_only".into()),
                ..Profile::default()
            },
        );
        config.profiles.insert(
            "hdr".into(),
            Profile {
                gamescope: Some(GamescopeConfig {
                    enabled: Some(true),
                    hdr: Some(true),
                    ..GamescopeConfig::default()
                }),
                ..Profile::default()
            },
        );
        config.games.insert(
            "elden-ring".into(),
            GameConfig {
                steam_app_id: Some(1_245_620),
                profiles: Some(vec!["hdr".into()]),
                overrides: Profile {
                    env: BTreeMap::from([("PROTON_ENABLE_NVAPI".into(), "1".into())]),
                    ..Profile::default()
                },
                ..GameConfig::default()
            },
        );
        config
    }

    #[test]
    fn builds_ordered_pipeline_with_steam_app_id_match() {
        let config = sample_config();
        let req = PlanRequest {
            command: vec!["/games/elden.exe".into(), "--fast".into()],
            steam_app_id: Some(1_245_620),
            scope_id: Some("42".into()),
            ..PlanRequest::default()
        };

        let plan = build_launch_plan(&config, &req).unwrap();
        assert_eq!(plan.matched_game.as_deref(), Some("elden-ring"));
        assert_eq!(plan.active_profiles, vec!["base", "hdr"]);
        assert_eq!(plan.program, "/run/current-system/sw/bin/systemd-run");
        assert_eq!(
            plan.args,
            vec![
                "--user",
                "--scope",
                "--quiet",
                "--collect",
                "--unit=rigg-elden-ring-42.scope",
                "--",
                "/nix/store/gm/bin/gamemoderun",
                "/nix/store/gs/bin/gamescope",
                "-W",
                "3440",
                "-H",
                "1440",
                "-r",
                "165",
                "-f",
                "--hdr-enabled",
                "--",
                "/nix/store/mh/bin/mangohud",
                "/games/elden.exe",
                "--fast",
            ]
        );
    }

    #[test]
    fn cli_minus_profile_validates_and_removes_default_profile() {
        let config = sample_config();
        let ok_req = PlanRequest {
            command: vec!["glxgears".into()],
            remove_profiles: vec!["base".into()],
            ..PlanRequest::default()
        };
        let plan = build_launch_plan(&config, &ok_req).unwrap();
        assert_eq!(plan.active_profiles, Vec::<String>::new());

        let bad_req = PlanRequest {
            command: vec!["glxgears".into()],
            remove_profiles: vec!["typo".into()],
            ..PlanRequest::default()
        };
        assert_eq!(
            build_launch_plan(&config, &bad_req),
            Err(PlanError::UnknownProfile("typo".into()))
        );
    }

    #[test]
    fn direct_mode_launches_via_umu_run_with_runner_and_prefix() {
        let mut config = sample_config();
        config.tools.umu_run = Some("/nix/store/umu/bin/umu-run".into());
        config.runners.insert(
            "ge".into(),
            RunnerConfig {
                path: "/nix/store/proton-ge".into(),
                description: None,
            },
        );
        config.games.insert(
            "cyberpunk".into(),
            GameConfig {
                exe: Some("/var/games/cyberpunk/bin/Cyberpunk2077.exe".into()),
                args: Some(vec!["--launcher-skip".into()]),
                runner: Some("ge".into()),
                umu_id: Some("umu-1091500".into()),
                ..GameConfig::default()
            },
        );

        let req = PlanRequest {
            command: vec!["cyberpunk".into()],
            remove_profiles: vec!["base".into()],
            default_prefix_dir: Some("/home/user/.local/share/rigg/prefixes/".into()),
            ..PlanRequest::default()
        };

        let plan = build_launch_plan(&config, &req).unwrap();
        assert_eq!(plan.program, "/nix/store/umu/bin/umu-run");
        assert_eq!(
            plan.env.get("WINEPREFIX").map(String::as_str),
            Some("/home/user/.local/share/rigg/prefixes/cyberpunk")
        );
    }

    #[test]
    fn steam_reaper_wrapper_extracts_real_exe_for_match_exe() {
        let mut config = Config::default();
        config.games.insert(
            "hollow".into(),
            GameConfig {
                match_exe: Some("hollow_knight".into()),
                ..GameConfig::default()
            },
        );
        let req = PlanRequest {
            command: vec![
                "/steam/ubuntu12_32/reaper".into(),
                "SteamLaunch".into(),
                "--".into(),
                "/games/hollow_knight.x86_64".into(),
            ],
            ..PlanRequest::default()
        };
        let plan = build_launch_plan(&config, &req).unwrap();
        assert_eq!(plan.matched_game.as_deref(), Some("hollow"));
    }

    #[test]
    fn relative_exe_does_not_set_working_dir() {
        assert_eq!(parent_dir("bin/game.exe"), None);
        assert_eq!(
            parent_dir("/var/games/game.exe").as_deref(),
            Some("/var/games")
        );
    }

    #[test]
    fn plans_save_mounts_and_injects_pressure_vessel_rw() {
        let mut config = sample_config();
        config.saves_dir = Some("/var/games/saves".into());
        config.runners.insert(
            "ge".into(),
            RunnerConfig {
                path: "/nix/store/proton-ge".into(),
                description: None,
            },
        );
        config.games.insert(
            "elden-ring".into(),
            GameConfig {
                exe: Some("/var/games/elden/eldenring.exe".into()),
                runner: Some("ge".into()),
                prefix: Some("/var/games/prefixes/elden-ring".into()),
                saves: Some(vec!["<appdata>/EldenRing".into()]),
                save_backup: Some(true),
                ludusavi_name: Some("ELDEN RING".into()),
                ..GameConfig::default()
            },
        );

        let req = PlanRequest {
            command: vec!["elden-ring".into()],
            remove_profiles: vec!["base".into()],
            ..PlanRequest::default()
        };

        let plan = build_launch_plan(&config, &req).unwrap();
        assert_eq!(plan.save_mounts.len(), 1);
        assert_eq!(
            plan.save_mounts[0].external_path,
            "/var/games/saves/elden-ring/0-eldenring"
        );
        assert_eq!(
            plan.env
                .get("PRESSURE_VESSEL_FILESYSTEMS_RW")
                .map(String::as_str),
            Some("/var/games/saves")
        );
        assert!(plan.save_backup);
        assert_eq!(plan.ludusavi_name.as_deref(), Some("ELDEN RING"));
    }

    #[test]
    fn adhoc_windows_exe_runs_via_umu_in_default_prefix() {
        let mut config = sample_config();
        config.tools.umu_run = Some("/nix/store/umu/bin/umu-run".into());
        config.default_runner = Some("ge".into());
        config.runners.insert(
            "ge".into(),
            RunnerConfig {
                path: "/nix/store/proton-ge".into(),
                description: None,
            },
        );

        let req = PlanRequest {
            command: vec!["/var/games/indie/setup.exe".into(), "/SILENT".into()],
            remove_profiles: vec!["base".into()],
            default_prefix_dir: Some("/home/user/.local/share/rigg/prefixes".into()),
            ..PlanRequest::default()
        };

        let plan = build_launch_plan(&config, &req).unwrap();
        assert_eq!(plan.program, "/nix/store/umu/bin/umu-run");
        assert_eq!(plan.args, vec!["/var/games/indie/setup.exe", "/SILENT"]);
        assert_eq!(plan.working_dir.as_deref(), Some("/var/games/indie"));
        assert_eq!(
            plan.env.get("PROTONPATH").map(String::as_str),
            Some("/nix/store/proton-ge")
        );
        assert_eq!(
            plan.env.get("WINEPREFIX").map(String::as_str),
            Some("/home/user/.local/share/rigg/prefixes/default")
        );
        assert_eq!(
            plan.env.get("GAMEID").map(String::as_str),
            Some("umu-default")
        );
    }
}
