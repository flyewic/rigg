//! `rigg` CLI binary.

#![forbid(unsafe_code)]
#![expect(clippy::print_stdout, reason = "CLI output")]
#![expect(clippy::print_stderr, reason = "CLI diagnostics")]

mod cli;
mod completions;
mod skill;

use std::env;
use std::path::Path;
use std::process::ExitCode;

use rigg_core::{
    CURATED_DEPS, ExecMode, FixRecipe, LaunchMode, LaunchPlan, PlanRequest, SteamCompatRequest,
    ValidationMode, build_exec_plan, build_launch_plan, build_steam_compat_plan, builtin_fixes,
    export_config_nix, export_game_nix, find_builtin_fix, plan_save_mounts,
    validate_config_with_mode,
};
use rigg_engine::{
    ConfigPaths, DepsMutation, EngineError, SaveMountAction, WinetricksRuntime,
    apply_fix_to_overrides, default_log_dir, default_ludusavi_backup_dir, default_prefix_dir,
    default_saves_dir, discover_sniper_run, discover_steam_compatdata_prefix,
    ensure_proton_prefix_initialized, execute_plan_with_log, fetch_lutris_installers,
    install_winetricks_deps, latest_game_log, list_active_scopes, list_game_logs,
    list_logged_games, load_config, load_file, mutate_overrides_deps, pick_deps_with_fzf,
    pick_game_with_fzf, prepare_run_log, run_ludusavi_backup, run_ludusavi_restore,
    search_lutris_games, snapshot_game_saves, spawn_shell, stop_scope, sync_missing_prefix_deps,
    sync_save_mounts,
};

use crate::cli::{
    Command, DepsCommand, FixesCommand, LaunchArgs, LogsArgs, SavesCommand, USAGE, parse_args,
};

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    let command = match parse_args(&args) {
        Ok(cmd) => cmd,
        Err(err) => {
            eprintln!("rigg: {err}");
            return ExitCode::from(2);
        }
    };

    match command {
        Command::Help => {
            println!("{USAGE}");
            ExitCode::SUCCESS
        }
        Command::Version => {
            println!("rigg {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        Command::Skill => {
            print!("{}", skill::SKILL_MANUAL);
            ExitCode::SUCCESS
        }
        Command::Completions(shell) => {
            print!("{}", completions::script(shell));
            ExitCode::SUCCESS
        }
        Command::Validate { path, mode } => run_validate(path.as_deref(), mode),
        Command::Profiles => run_profiles(),
        Command::Runners => run_runners(),
        Command::Games => run_games(),
        Command::Ps => run_ps(),
        Command::Kill { query } => run_kill(&query),
        Command::Shell { game, launch } => run_shell(&game, launch),
        Command::Exec {
            game,
            target,
            extra_args,
            mode,
            launch,
        } => run_exec(&game, &target, &extra_args, mode, launch),
        Command::Deps(deps_cmd) => run_deps(deps_cmd),
        Command::Fixes(fixes_cmd) => run_fixes(fixes_cmd),
        Command::Logs(logs_args) => run_logs(&logs_args),
        Command::Saves(saves_cmd) => run_saves(saves_cmd),
        Command::ExportNix { game, file } => run_export_nix(game.as_deref(), file.as_deref()),
        Command::Explain {
            launch,
            steam_compat,
        } => {
            if steam_compat {
                run_explain_steam_compat(launch)
            } else {
                run_explain(launch)
            }
        }
        Command::SteamCompat { verb, command } => run_steam_compat(&verb, &command),
        Command::Run(launch) => run_launch(launch),
    }
}

fn run_validate(path: Option<&Path>, mode: ValidationMode) -> ExitCode {
    let (config, label) = if let Some(file) = path {
        match load_file(file) {
            Ok(cfg) => (cfg, file.display().to_string()),
            Err(err) => {
                eprintln!("rigg: {err}");
                return ExitCode::FAILURE;
            }
        }
    } else {
        match load_config(&ConfigPaths::discover()) {
            Ok(loaded) => {
                let label = if loaded.loaded_files.is_empty() {
                    "default config (no files found)".to_owned()
                } else {
                    loaded
                        .loaded_files
                        .iter()
                        .map(|p| p.display().to_string())
                        .collect::<Vec<_>>()
                        .join(", ")
                };
                (loaded.config, label)
            }
            Err(err) => {
                eprintln!("rigg: {err}");
                return ExitCode::FAILURE;
            }
        }
    };

    match validate_config_with_mode(&config, mode) {
        Ok(()) => {
            println!("ok: {label}");
            ExitCode::SUCCESS
        }
        Err(errors) => {
            eprintln!("rigg: validation failed for {label}:");
            for err in errors {
                eprintln!("  - {err}");
            }
            ExitCode::FAILURE
        }
    }
}

fn run_profiles() -> ExitCode {
    let loaded = match load_config(&ConfigPaths::discover()) {
        Ok(loaded) => loaded,
        Err(err) => {
            eprintln!("rigg: {err}");
            return ExitCode::FAILURE;
        }
    };

    if loaded.config.profiles.is_empty() {
        println!("No profiles configured.");
        return ExitCode::SUCCESS;
    }

    let defaults = loaded.config.default_profiles_slice();
    for name in loaded.config.profiles.keys() {
        if defaults.contains(name) {
            println!("{name} (default)");
        } else {
            println!("{name}");
        }
    }
    ExitCode::SUCCESS
}

fn run_runners() -> ExitCode {
    let loaded = match load_config(&ConfigPaths::discover()) {
        Ok(loaded) => loaded,
        Err(err) => {
            eprintln!("rigg: {err}");
            return ExitCode::FAILURE;
        }
    };

    if loaded.config.runners.is_empty() {
        println!("No runners registered.");
        return ExitCode::SUCCESS;
    }

    for (name, runner) in &loaded.config.runners {
        match &runner.description {
            Some(desc) => println!("{name}\t{}\t({desc})", runner.path),
            None => println!("{name}\t{}", runner.path),
        }
    }
    ExitCode::SUCCESS
}

fn run_games() -> ExitCode {
    let loaded = match load_config(&ConfigPaths::discover()) {
        Ok(loaded) => loaded,
        Err(err) => {
            eprintln!("rigg: {err}");
            return ExitCode::FAILURE;
        }
    };

    if loaded.config.games.is_empty() {
        println!("No games configured.");
        return ExitCode::SUCCESS;
    }

    for (name, game) in &loaded.config.games {
        let mut details = Vec::new();
        if let Some(app_id) = game.steam_app_id {
            details.push(format!("steam:{app_id}"));
        }
        if let Some(runner) = &game.runner {
            details.push(format!("runner:{runner}"));
        }
        if let Some(exe) = &game.exe {
            details.push(exe.clone());
        }
        if details.is_empty() {
            println!("{name}");
        } else {
            println!("{name}\t{}", details.join("  "));
        }
    }
    ExitCode::SUCCESS
}

fn run_shell(game: &str, mut launch: LaunchArgs) -> ExitCode {
    let loaded = match load_config(&ConfigPaths::discover()) {
        Ok(loaded) => loaded,
        Err(err) => {
            eprintln!("rigg: {err}");
            return ExitCode::FAILURE;
        }
    };

    let shell_command = std::mem::take(&mut launch.command);
    launch.explicit_game = Some(game.to_owned());
    let has_exe = loaded
        .config
        .games
        .get(game)
        .is_some_and(|g| g.exe.is_some());
    if !has_exe {
        launch.command.push("sh".to_owned());
    }

    let req = to_plan_request(launch);
    let plan = match build_launch_plan(&loaded.config, &req) {
        Ok(plan) => plan,
        Err(err) => {
            eprintln!("rigg: {err}");
            return ExitCode::FAILURE;
        }
    };

    match spawn_shell(&plan, &shell_command) {
        Ok(code) => ExitCode::from(u8::try_from(code).unwrap_or(1)),
        Err(err) => {
            report_engine_error(&err);
            ExitCode::FAILURE
        }
    }
}

fn run_exec(
    game: &str,
    target: &str,
    extra_args: &[String],
    mode: ExecMode,
    launch: LaunchArgs,
) -> ExitCode {
    let loaded = match load_config(&ConfigPaths::discover()) {
        Ok(loaded) => loaded,
        Err(err) => {
            eprintln!("rigg: {err}");
            return ExitCode::FAILURE;
        }
    };

    let req = to_plan_request(launch);
    let plan = match build_exec_plan(&loaded.config, &req, game, target, extra_args, mode) {
        Ok(plan) => plan,
        Err(err) => {
            eprintln!("rigg: {err}");
            return ExitCode::FAILURE;
        }
    };

    let log_path = prepare_optional_log(&plan);
    match execute_plan_with_log(&plan, log_path.as_deref()) {
        Ok(outcome) => ExitCode::from(u8::try_from(outcome.exit_code).unwrap_or(1)),
        Err(err) => {
            report_engine_error(&err);
            ExitCode::FAILURE
        }
    }
}

fn run_deps(cmd: DepsCommand) -> ExitCode {
    match cmd {
        DepsCommand::Catalog => {
            for entry in CURATED_DEPS {
                println!(
                    "{:<16} [{:<7}]  {}",
                    entry.verb, entry.category, entry.description
                );
            }
            ExitCode::SUCCESS
        }
        DepsCommand::List { game } => run_deps_list(&game),
        DepsCommand::Sync { game } => run_deps_sync(&game),
        DepsCommand::Add {
            game,
            verbs,
            install,
        } => run_deps_add(&game, &verbs, install),
        DepsCommand::Remove { game, verbs } => run_deps_remove(&game, &verbs),
        DepsCommand::Pick { game, install } => run_deps_pick(game.as_deref(), install),
    }
}

fn resolve_game_plan_for_env(
    config: &rigg_core::Config,
    game: &str,
) -> Result<LaunchPlan, rigg_core::PlanError> {
    let mut launch = LaunchArgs {
        explicit_game: Some(game.to_owned()),
        ..LaunchArgs::default()
    };
    let has_exe = config.games.get(game).is_some_and(|g| g.exe.is_some());
    if !has_exe {
        launch.command.push("sh".to_owned());
    }
    let mut plan = build_launch_plan(config, &to_plan_request(launch))?;

    // For Steam-managed games without an explicit `prefix`, prefer Steam's compatdata pfx
    // over a synthetic default prefix dir so `rigg saves` and `rigg deps` target the real prefix.
    if let Some(cfg) = config.games.get(game)
        && cfg.prefix.is_none()
        && let Some(app_id) = cfg.steam_app_id
        && let Some(steam_pfx) = discover_steam_compatdata_prefix(app_id)
    {
        plan.env.insert("WINEPREFIX".to_owned(), steam_pfx.clone());
        let saves = cfg.saves_slice();
        if !saves.is_empty()
            && let Some(saves_dir) = resolve_effective_saves_dir(config)
        {
            plan.save_mounts = plan_save_mounts(&saves_dir, game, &steam_pfx, saves);
        }
    }

    Ok(plan)
}

fn winetricks_runtime_for_plan(config: &rigg_core::Config, plan: &LaunchPlan) -> WinetricksRuntime {
    if plan.env.contains_key("PROTONPATH") {
        WinetricksRuntime::Umu {
            umu_run_bin: config.tools.umu_run_bin().to_owned(),
        }
    } else {
        WinetricksRuntime::Plain {
            winetricks_bin: config.tools.winetricks_bin().to_owned(),
        }
    }
}

fn run_deps_list(game: &str) -> ExitCode {
    let loaded = match load_config(&ConfigPaths::discover()) {
        Ok(loaded) => loaded,
        Err(err) => {
            eprintln!("rigg: {err}");
            return ExitCode::FAILURE;
        }
    };

    let plan = match resolve_game_plan_for_env(&loaded.config, game) {
        Ok(plan) => plan,
        Err(err) => {
            eprintln!("rigg: {err}");
            return ExitCode::FAILURE;
        }
    };

    if plan.deps.is_empty() {
        println!("No deps configured for `{game}`.");
    } else {
        for dep in &plan.deps {
            println!("{dep}");
        }
    }
    ExitCode::SUCCESS
}

fn run_deps_sync(game: &str) -> ExitCode {
    let loaded = match load_config(&ConfigPaths::discover()) {
        Ok(loaded) => loaded,
        Err(err) => {
            eprintln!("rigg: {err}");
            return ExitCode::FAILURE;
        }
    };

    let plan = match resolve_game_plan_for_env(&loaded.config, game) {
        Ok(plan) => plan,
        Err(err) => {
            eprintln!("rigg: {err}");
            return ExitCode::FAILURE;
        }
    };

    if plan.deps.is_empty() {
        println!("No deps configured for `{game}`.");
        return ExitCode::SUCCESS;
    }

    let runtime = winetricks_runtime_for_plan(&loaded.config, &plan);
    println!(
        "installing {} dep(s) for `{game}`: {}",
        plan.deps.len(),
        plan.deps.join(", ")
    );
    match install_winetricks_deps(&runtime, &plan, &plan.deps) {
        Ok(code) => ExitCode::from(u8::try_from(code).unwrap_or(1)),
        Err(err) => {
            report_engine_error(&err);
            ExitCode::FAILURE
        }
    }
}

#[expect(
    clippy::fn_params_excessive_bools,
    reason = "CLI flag for optional immediate winetricks install"
)]
fn run_deps_add(game: &str, verbs: &[String], install: bool) -> ExitCode {
    let paths = ConfigPaths::discover();
    let Some(overrides_path) = &paths.user_overrides else {
        eprintln!("rigg: could not determine overrides.toml path");
        return ExitCode::FAILURE;
    };

    // Validate the game and WINEPREFIX before mutating overrides.toml when `--install` is requested.
    if install {
        let loaded = match load_config(&paths) {
            Ok(loaded) => loaded,
            Err(err) => {
                eprintln!("rigg: {err}");
                return ExitCode::FAILURE;
            }
        };
        let plan = match resolve_game_plan_for_env(&loaded.config, game) {
            Ok(plan) => plan,
            Err(err) => {
                eprintln!("rigg: {err}");
                return ExitCode::FAILURE;
            }
        };
        if !plan.env.contains_key("WINEPREFIX") {
            eprintln!("rigg: {}", EngineError::MissingWinePrefix);
            return ExitCode::FAILURE;
        }
    }

    let added = match mutate_overrides_deps(overrides_path, game, verbs, DepsMutation::Add) {
        Ok(added) => added,
        Err(err) => {
            eprintln!("rigg: {err}");
            return ExitCode::FAILURE;
        }
    };

    if added.is_empty() {
        println!("No new deps added for `{game}` (already present).");
    } else {
        println!(
            "added deps for `{game}` in {}: {}",
            overrides_path.display(),
            added.join(", ")
        );
    }

    if install {
        let loaded = match load_config(&paths) {
            Ok(loaded) => loaded,
            Err(err) => {
                eprintln!("rigg: {err}");
                return ExitCode::FAILURE;
            }
        };
        let plan = match resolve_game_plan_for_env(&loaded.config, game) {
            Ok(plan) => plan,
            Err(err) => {
                eprintln!("rigg: {err}");
                return ExitCode::FAILURE;
            }
        };
        let runtime = winetricks_runtime_for_plan(&loaded.config, &plan);
        match install_winetricks_deps(&runtime, &plan, verbs) {
            Ok(code) => return ExitCode::from(u8::try_from(code).unwrap_or(1)),
            Err(err) => {
                report_engine_error(&err);
                return ExitCode::FAILURE;
            }
        }
    } else if !added.is_empty() {
        println!(
            "Run `rigg deps sync {game}` to install, or `rigg export-nix {game}` to copy to Nix."
        );
    }

    ExitCode::SUCCESS
}

fn run_deps_remove(game: &str, verbs: &[String]) -> ExitCode {
    let paths = ConfigPaths::discover();
    let Some(overrides_path) = &paths.user_overrides else {
        eprintln!("rigg: could not determine overrides.toml path");
        return ExitCode::FAILURE;
    };

    match mutate_overrides_deps(overrides_path, game, verbs, DepsMutation::Remove) {
        Ok(removed) if removed.is_empty() => {
            println!("No matching deps removed for `{game}`.");
            ExitCode::SUCCESS
        }
        Ok(removed) => {
            println!(
                "removed deps for `{game}` in {}: {}",
                overrides_path.display(),
                removed.join(", ")
            );
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("rigg: {err}");
            ExitCode::FAILURE
        }
    }
}

#[expect(
    clippy::fn_params_excessive_bools,
    reason = "CLI flag for optional immediate winetricks install"
)]
fn run_deps_pick(game: Option<&str>, install: bool) -> ExitCode {
    let paths = ConfigPaths::discover();
    let loaded = match load_config(&paths) {
        Ok(loaded) => loaded,
        Err(err) => {
            eprintln!("rigg: {err}");
            return ExitCode::FAILURE;
        }
    };

    let fzf_bin = loaded.config.tools.fzf_bin();
    let selected_game = if let Some(name) = game {
        name.to_owned()
    } else {
        let games: Vec<String> = loaded.config.games.keys().cloned().collect();
        if games.is_empty() {
            eprintln!("rigg: no games configured yet; pass a game name: `rigg deps <game>`");
            return ExitCode::FAILURE;
        }
        match pick_game_with_fzf(fzf_bin, &games) {
            Ok(Some(chosen)) => chosen,
            Ok(None) => return ExitCode::SUCCESS,
            Err(err) => {
                eprintln!("rigg: {err}");
                return ExitCode::FAILURE;
            }
        }
    };

    let existing_deps =
        resolve_game_plan_for_env(&loaded.config, &selected_game).map_or_default(|plan| plan.deps);

    let picked = match pick_deps_with_fzf(fzf_bin, &selected_game, &existing_deps) {
        Ok(verbs) => verbs,
        Err(err) => {
            eprintln!("rigg: {err}");
            return ExitCode::FAILURE;
        }
    };

    if picked.is_empty() {
        return ExitCode::SUCCESS;
    }

    run_deps_add(&selected_game, &picked, install)
}

fn run_logs(args: &LogsArgs) -> ExitCode {
    let Some(base_dir) = default_log_dir() else {
        eprintln!("rigg: could not determine log directory (set RIGG_LOG_DIR)");
        return ExitCode::FAILURE;
    };

    let Some(game) = &args.game else {
        if args.tail_lines.is_some() {
            eprintln!("rigg: `-n`/`--lines` requires a <GAME> argument");
            return ExitCode::from(2);
        }
        if args.path_only {
            println!("{}", base_dir.display());
            return ExitCode::SUCCESS;
        }
        match list_logged_games(&base_dir) {
            Ok(games) if games.is_empty() => {
                println!("No game logs recorded in {}.", base_dir.display());
                return ExitCode::SUCCESS;
            }
            Ok(games) => {
                for (slug, count) in games {
                    println!("{slug}\t({count} run(s))");
                }
                return ExitCode::SUCCESS;
            }
            Err(err) => {
                eprintln!("rigg: {err}");
                return ExitCode::FAILURE;
            }
        }
    };

    if args.list {
        match list_game_logs(&base_dir, game) {
            Ok(files) if files.is_empty() => {
                println!("No logs found for `{game}`.");
                return ExitCode::SUCCESS;
            }
            Ok(files) => {
                for file in files {
                    println!("{}", file.display());
                }
                return ExitCode::SUCCESS;
            }
            Err(err) => {
                eprintln!("rigg: {err}");
                return ExitCode::FAILURE;
            }
        }
    }

    let latest = match latest_game_log(&base_dir, game) {
        Ok(Some(path)) => path,
        Ok(None) => {
            eprintln!("rigg: no logs found for `{game}`");
            return ExitCode::FAILURE;
        }
        Err(err) => {
            eprintln!("rigg: {err}");
            return ExitCode::FAILURE;
        }
    };

    if args.path_only {
        println!("{}", latest.display());
        return ExitCode::SUCCESS;
    }

    let bytes = match std::fs::read(&latest) {
        Ok(raw) => raw,
        Err(err) => {
            eprintln!("rigg: failed to read `{}`: {err}", latest.display());
            return ExitCode::FAILURE;
        }
    };
    let contents = String::from_utf8_lossy(&bytes);

    if let Some(limit) = args.tail_lines {
        let lines: Vec<&str> = contents.lines().collect();
        let start = lines.len().saturating_sub(limit);
        for line in lines.get(start..).unwrap_or(&[]) {
            println!("{line}");
        }
    } else {
        print!("{contents}");
    }
    ExitCode::SUCCESS
}

fn prepare_optional_log(plan: &LaunchPlan) -> Option<std::path::PathBuf> {
    let base_dir = default_log_dir()?;
    prepare_run_log(&base_dir, &plan.scope_label).ok()
}

fn resolve_effective_saves_dir(config: &rigg_core::Config) -> Option<String> {
    config
        .saves_dir
        .clone()
        .filter(|dir| !dir.trim().is_empty())
        .or_else(default_saves_dir)
}

fn run_saves(cmd: SavesCommand) -> ExitCode {
    match cmd {
        SavesCommand::List { game } => run_saves_list(game.as_deref()),
        SavesCommand::Link { game } => run_saves_link(&game),
        SavesCommand::Snapshot { game } => run_saves_snapshot(&game),
        SavesCommand::Backup { game } => run_saves_ludusavi(&game, LudusaviOp::Backup),
        SavesCommand::Restore { game } => run_saves_ludusavi(&game, LudusaviOp::Restore),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LudusaviOp {
    Backup,
    Restore,
}

fn run_saves_list(game: Option<&str>) -> ExitCode {
    let loaded = match load_config(&ConfigPaths::discover()) {
        Ok(loaded) => loaded,
        Err(err) => {
            eprintln!("rigg: {err}");
            return ExitCode::FAILURE;
        }
    };

    if let Some(name) = game {
        let plan = match resolve_game_plan_for_env(&loaded.config, name) {
            Ok(plan) => plan,
            Err(err) => {
                eprintln!("rigg: {err}");
                return ExitCode::FAILURE;
            }
        };
        if plan.save_mounts.is_empty() {
            println!(
                "No external save mounts resolved for `{name}` (configure `saves` and `prefix`/`runner`)."
            );
        } else {
            for mount in &plan.save_mounts {
                let prefix_path = Path::new(&mount.prefix_path);
                let external_path = Path::new(&mount.external_path);
                let status = match std::fs::symlink_metadata(prefix_path) {
                    Ok(meta) if meta.file_type().is_symlink() => {
                        if std::fs::read_link(prefix_path).ok().as_deref() == Some(external_path) {
                            "linked"
                        } else {
                            "wrong-link"
                        }
                    }
                    _ => "unlinked",
                };
                println!(
                    "[{status}] {}\n  prefix:   {}\n  external: {}",
                    mount.spec, mount.prefix_path, mount.external_path
                );
            }
        }
        if plan.save_backup {
            println!(
                "auto-backup: enabled (ludusavi: {})",
                plan.ludusavi_name.as_deref().unwrap_or(name)
            );
        }
        return ExitCode::SUCCESS;
    }

    let mut found = false;
    for (name, cfg) in &loaded.config.games {
        let saves = cfg.saves_slice();
        if saves.is_empty() && !cfg.save_backup.unwrap_or(false) {
            continue;
        }
        found = true;
        let backup = if cfg.save_backup.unwrap_or(false) {
            " [auto-backup]"
        } else {
            ""
        };
        println!("{name}\t{} mount(s){backup}", saves.len());
    }
    if !found {
        println!("No games have `saves` or `save_backup` configured.");
    }
    ExitCode::SUCCESS
}

fn run_saves_link(game: &str) -> ExitCode {
    let loaded = match load_config(&ConfigPaths::discover()) {
        Ok(loaded) => loaded,
        Err(err) => {
            eprintln!("rigg: {err}");
            return ExitCode::FAILURE;
        }
    };

    let plan = match resolve_game_plan_for_env(&loaded.config, game) {
        Ok(plan) => plan,
        Err(err) => {
            eprintln!("rigg: {err}");
            return ExitCode::FAILURE;
        }
    };

    if plan.save_mounts.is_empty() {
        eprintln!(
            "rigg: no save mounts resolved for `{game}` (configure `saves` and `prefix`/`runner`)"
        );
        return ExitCode::FAILURE;
    }

    match sync_save_mounts(&plan.save_mounts) {
        Ok(actions) => {
            for (mount, action) in actions {
                match action {
                    SaveMountAction::AlreadyLinked => {
                        println!(
                            "already linked: {} -> {}",
                            mount.prefix_path, mount.external_path
                        );
                    }
                    SaveMountAction::Linked => {
                        println!("linked: {} -> {}", mount.prefix_path, mount.external_path);
                    }
                    SaveMountAction::MigratedAndLinked => {
                        println!(
                            "migrated & linked: {} -> {}",
                            mount.prefix_path, mount.external_path
                        );
                    }
                    SaveMountAction::BackedUpAndLinked { backup_path } => {
                        println!(
                            "backed up existing prefix saves to {} and linked {} -> {}",
                            backup_path.display(),
                            mount.prefix_path,
                            mount.external_path
                        );
                    }
                }
            }
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("rigg: {err}");
            ExitCode::FAILURE
        }
    }
}

fn run_saves_snapshot(game: &str) -> ExitCode {
    let loaded = match load_config(&ConfigPaths::discover()) {
        Ok(loaded) => loaded,
        Err(err) => {
            eprintln!("rigg: {err}");
            return ExitCode::FAILURE;
        }
    };

    let Some(saves_dir) = resolve_effective_saves_dir(&loaded.config) else {
        eprintln!("rigg: could not determine saves directory (set `saves_dir` or RIGG_SAVES_DIR)");
        return ExitCode::FAILURE;
    };

    match snapshot_game_saves(&saves_dir, game) {
        Ok(dest) => {
            println!("snapshot created: {}", dest.display());
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("rigg: {err}");
            ExitCode::FAILURE
        }
    }
}

fn run_saves_ludusavi(game: &str, op: LudusaviOp) -> ExitCode {
    let loaded = match load_config(&ConfigPaths::discover()) {
        Ok(loaded) => loaded,
        Err(err) => {
            eprintln!("rigg: {err}");
            return ExitCode::FAILURE;
        }
    };

    let Some(saves_dir) = resolve_effective_saves_dir(&loaded.config) else {
        eprintln!("rigg: could not determine saves directory (set `saves_dir` or RIGG_SAVES_DIR)");
        return ExitCode::FAILURE;
    };

    let plan = match resolve_game_plan_for_env(&loaded.config, game) {
        Ok(plan) => plan,
        Err(err) => {
            eprintln!("rigg: {err}");
            return ExitCode::FAILURE;
        }
    };

    let title = plan.ludusavi_name.as_deref().unwrap_or(game);
    let backup_dir = default_ludusavi_backup_dir(&saves_dir);
    let wineprefix = plan.env.get("WINEPREFIX").map(String::as_str);
    let ludusavi_bin = loaded.config.tools.ludusavi_bin();

    let result = match op {
        LudusaviOp::Backup => run_ludusavi_backup(ludusavi_bin, title, &backup_dir, wineprefix),
        LudusaviOp::Restore => run_ludusavi_restore(ludusavi_bin, title, &backup_dir),
    };

    match result {
        Ok(()) => {
            let verb = match op {
                LudusaviOp::Backup => "backed up",
                LudusaviOp::Restore => "restored",
            };
            println!("{verb} `{title}` via ludusavi ({})", backup_dir.display());
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("rigg: {err}");
            ExitCode::FAILURE
        }
    }
}

fn sync_plan_saves_before_launch(plan: &LaunchPlan) {
    if plan.save_mounts.is_empty() {
        return;
    }
    // Avoid pre-creating `drive_c/users/steamuser/...` inside an uninitialized prefix;
    // Proton/Wine will initialize `drive_c` on first run, and saves link on subsequent runs
    // (or immediately in `run_steam_compat`, which initializes `pfx/` first).
    if let Some(pfx) = plan.env.get("WINEPREFIX")
        && !Path::new(pfx).join("drive_c").is_dir()
    {
        eprintln!(
            "rigg: note: prefix `{pfx}` is not initialized yet; skipping pre-launch save symlinks until next launch"
        );
        return;
    }
    if let Err(err) = sync_save_mounts(&plan.save_mounts) {
        eprintln!("rigg: warning: save mount sync failed: {err}");
    }
}

fn run_post_exit_save_backup(config: &rigg_core::Config, plan: &LaunchPlan) {
    if !plan.save_backup {
        return;
    }
    let Some(saves_dir) = resolve_effective_saves_dir(config) else {
        eprintln!("rigg: warning: save_backup enabled but saves_dir could not be resolved");
        return;
    };
    let Some(title) = plan
        .ludusavi_name
        .as_deref()
        .or(plan.matched_game.as_deref())
    else {
        return;
    };
    let backup_dir = default_ludusavi_backup_dir(&saves_dir);
    let wineprefix = plan.env.get("WINEPREFIX").map(String::as_str);
    let ludusavi_bin = config.tools.ludusavi_bin();
    if let Err(err) = run_ludusavi_backup(ludusavi_bin, title, &backup_dir, wineprefix) {
        eprintln!("rigg: warning: post-exit ludusavi backup failed: {err}");
    }
}

fn run_fixes(cmd: FixesCommand) -> ExitCode {
    match cmd {
        FixesCommand::List => {
            let fixes = builtin_fixes();
            if fixes.is_empty() {
                println!("No built-in game fixes.");
                return ExitCode::SUCCESS;
            }
            for item in fixes {
                let app_id = item
                    .recipe
                    .steam_app_id
                    .map_or_else(|| "-".to_owned(), |id| id.to_string());
                let runner = item.recipe.runner.as_deref().unwrap_or("proton");
                println!(
                    "{:<18} steam:{:<9} [{:<6}]  {}",
                    item.slug, app_id, runner, item.recipe.name
                );
            }
            ExitCode::SUCCESS
        }
        FixesCommand::Show { query } => {
            let Some(item) = find_builtin_fix(&query) else {
                eprintln!(
                    "rigg: no built-in fix matching `{query}` (try `rigg fixes list` or `rigg fixes lookup {query}`)"
                );
                return ExitCode::FAILURE;
            };
            println!("slug: {}", item.slug);
            print_fix_recipe(&item.recipe);
            ExitCode::SUCCESS
        }
        FixesCommand::Apply { query, as_game } => {
            let Some(item) = find_builtin_fix(&query) else {
                eprintln!("rigg: no built-in fix matching `{query}`");
                return ExitCode::FAILURE;
            };
            let target_game = as_game.unwrap_or(item.slug);
            apply_recipe_to_local_overrides(&target_game, &item.recipe)
        }
        FixesCommand::Lookup { query, apply_as } => run_fixes_lookup(&query, apply_as.as_deref()),
    }
}

fn run_fixes_lookup(query: &str, apply_as: Option<&str>) -> ExitCode {
    let hits = match search_lutris_games(query) {
        Ok(hits) => hits,
        Err(err) => {
            eprintln!("rigg: {err}");
            return ExitCode::FAILURE;
        }
    };

    let Some(best) = hits.first() else {
        println!("No Lutris games found for `{query}`.");
        return if apply_as.is_some() {
            ExitCode::FAILURE
        } else {
            ExitCode::SUCCESS
        };
    };

    println!(
        "Lutris match: {} (slug: {}){}",
        best.name,
        best.slug,
        best.steam_app_id
            .map_or_else(String::new, |id| format!(" [steam:{id}]"))
    );

    let recipes = match fetch_lutris_installers(&best.slug) {
        Ok(recipes) => recipes,
        Err(err) => {
            eprintln!("rigg: {err}");
            return ExitCode::FAILURE;
        }
    };

    if recipes.is_empty() {
        println!("No Lutris installers found for `{}`.", best.slug);
        return if apply_as.is_some() {
            ExitCode::FAILURE
        } else {
            ExitCode::SUCCESS
        };
    }

    let chosen = recipes
        .iter()
        .find(|r| !r.deps.is_empty() || !r.env.is_empty() || !r.args.is_empty())
        .or_else(|| recipes.first());

    let Some(recipe) = chosen else {
        return ExitCode::SUCCESS;
    };

    print_fix_recipe(recipe);

    if let Some(target_game) = apply_as {
        return apply_recipe_to_local_overrides(target_game, recipe);
    }

    println!(
        "\nRun `rigg fixes lookup \"{query}\" --apply {}` to save to overrides.toml.",
        best.slug
    );
    ExitCode::SUCCESS
}

fn apply_recipe_to_local_overrides(game: &str, recipe: &FixRecipe) -> ExitCode {
    let paths = ConfigPaths::discover();
    let Some(overrides_path) = &paths.user_overrides else {
        eprintln!("rigg: could not determine overrides.toml path");
        return ExitCode::FAILURE;
    };

    if let Err(err) = apply_fix_to_overrides(overrides_path, game, recipe) {
        eprintln!("rigg: {err}");
        return ExitCode::FAILURE;
    }

    println!(
        "applied fix `{}` as `games.{game}` in {}",
        recipe.name,
        overrides_path.display()
    );
    println!("Run `rigg export-nix {game}` to copy to Nix.");
    ExitCode::SUCCESS
}

fn print_fix_recipe(recipe: &FixRecipe) {
    println!("name: {}", recipe.name);
    if let Some(id) = recipe.steam_app_id {
        println!("steam_app_id: {id}");
    }
    if let Some(umu_id) = &recipe.umu_id {
        println!("umu_id: {umu_id}");
    }
    if let Some(runner) = &recipe.runner {
        println!("runner: {runner}");
    }
    if !recipe.args.is_empty() {
        println!("args: {}", recipe.args.join(" "));
    }
    if !recipe.deps.is_empty() {
        println!("deps: {}", recipe.deps.join(", "));
    }
    if !recipe.saves.is_empty() {
        println!("saves: {}", recipe.saves.join(", "));
    }
    if !recipe.env.is_empty() {
        println!("env:");
        for (k, v) in &recipe.env {
            println!("  {k}={v}");
        }
    }
    if !recipe.notes.is_empty() {
        println!("notes:");
        for note in &recipe.notes {
            println!("  - {note}");
        }
    }
    if !recipe.sources.is_empty() {
        println!("sources:");
        for src in &recipe.sources {
            println!("  - {src}");
        }
    }
}

fn run_export_nix(game: Option<&str>, file: Option<&Path>) -> ExitCode {
    let paths = ConfigPaths::discover();
    let target_path = if let Some(explicit) = file {
        explicit.to_path_buf()
    } else if let Some(overrides) = paths.user_overrides {
        overrides
    } else {
        eprintln!("rigg: could not determine overrides.toml path; pass --file <path>");
        return ExitCode::FAILURE;
    };

    let config = match load_file(&target_path) {
        Ok(cfg) => cfg,
        Err(err) => {
            eprintln!("rigg: {err}");
            return ExitCode::FAILURE;
        }
    };

    if let Some(name) = game {
        let Some(entry) = config.games.get(name) else {
            eprintln!("rigg: game `{name}` not found in {}", target_path.display());
            return ExitCode::FAILURE;
        };
        print!("{}", export_game_nix(name, entry));
    } else {
        print!("{}", export_config_nix(&config));
    }
    ExitCode::SUCCESS
}

fn run_ps() -> ExitCode {
    match list_active_scopes() {
        Ok(units) if units.is_empty() => {
            println!("No active rigg scopes.");
            ExitCode::SUCCESS
        }
        Ok(units) => {
            for unit in units {
                println!("{unit}");
            }
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("rigg: {err}");
            ExitCode::FAILURE
        }
    }
}

fn run_kill(query: &str) -> ExitCode {
    match stop_scope(query) {
        Ok(unit) => {
            println!("stopped {unit}");
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("rigg: {err}");
            ExitCode::FAILURE
        }
    }
}

fn run_steam_compat(verb: &str, command: &[String]) -> ExitCode {
    let loaded = match load_config(&ConfigPaths::discover()) {
        Ok(loaded) => loaded,
        Err(err) => {
            eprintln!("rigg: {err}");
            return ExitCode::FAILURE;
        }
    };

    let req = SteamCompatRequest {
        verb: verb.to_owned(),
        command: command.to_vec(),
        explicit_game: None,
        add_profiles: Vec::new(),
        remove_profiles: Vec::new(),
        extra_env: std::collections::BTreeMap::new(),
        steam_app_id: current_steam_app_id(),
        compat_data_path: env::var("STEAM_COMPAT_DATA_PATH")
            .ok()
            .filter(|s| !s.is_empty()),
        sniper_run_bin: discover_sniper_run(),
        scope_id: Some(std::process::id().to_string()),
        default_saves_dir: default_saves_dir(),
    };

    let plan = match build_steam_compat_plan(&loaded.config, &req) {
        Ok(plan) => plan,
        Err(err) => {
            eprintln!("rigg: {err}");
            return ExitCode::FAILURE;
        }
    };

    if plan.is_noop {
        return ExitCode::SUCCESS;
    }

    if plan.is_game_launch
        && let Some(compat_data) = &plan.compat_data_path
    {
        let compat_dir = Path::new(compat_data);
        if !plan.launch.save_mounts.is_empty()
            && let Err(err) = ensure_proton_prefix_initialized(compat_dir, &plan)
        {
            eprintln!("rigg: warning: prefix init before save sync failed: {err}");
        }
        let winetricks = loaded.config.tools.winetricks_bin();
        if let Err(err) = sync_missing_prefix_deps(winetricks, compat_dir, &plan) {
            eprintln!("rigg: warning: dep auto-sync failed: {err}");
        }
    }

    if plan.is_game_launch {
        sync_plan_saves_before_launch(&plan.launch);
    }

    let log_path = if plan.is_game_launch {
        prepare_optional_log(&plan.launch)
    } else {
        None
    };

    match execute_plan_with_log(&plan.launch, log_path.as_deref()) {
        Ok(outcome) => {
            if plan.is_game_launch {
                run_post_exit_save_backup(&loaded.config, &plan.launch);
            }
            for err in &outcome.companion_errors {
                eprintln!("rigg: {err}");
            }
            for err in &outcome.post_hook_errors {
                eprintln!("rigg: {err}");
            }
            ExitCode::from(u8::try_from(outcome.exit_code).unwrap_or(1))
        }
        Err(err) => {
            report_engine_error(&err);
            ExitCode::FAILURE
        }
    }
}

fn run_explain_steam_compat(mut launch: LaunchArgs) -> ExitCode {
    if launch.command.is_empty() {
        launch.command.push("<game.exe>".to_owned());
    }

    let loaded = match load_config(&ConfigPaths::discover()) {
        Ok(loaded) => loaded,
        Err(err) => {
            eprintln!("rigg: {err}");
            return ExitCode::FAILURE;
        }
    };

    let req = SteamCompatRequest {
        verb: "waitforexitandrun".to_owned(),
        command: launch.command,
        explicit_game: launch.explicit_game,
        add_profiles: launch.add_profiles,
        remove_profiles: launch.remove_profiles,
        extra_env: launch.extra_env,
        steam_app_id: current_steam_app_id(),
        compat_data_path: env::var("STEAM_COMPAT_DATA_PATH")
            .ok()
            .filter(|s| !s.is_empty()),
        sniper_run_bin: discover_sniper_run(),
        scope_id: Some(std::process::id().to_string()),
        default_saves_dir: default_saves_dir(),
    };

    let plan = match build_steam_compat_plan(&loaded.config, &req) {
        Ok(plan) => plan,
        Err(err) => {
            eprintln!("rigg: {err}");
            return ExitCode::FAILURE;
        }
    };

    println!("mode: steam-compat");
    println!("runner: {} ({})", plan.runner_label, plan.runner_path);
    print_explain(&loaded.loaded_files, &plan.launch);
    ExitCode::SUCCESS
}

fn current_steam_app_id() -> Option<u64> {
    parse_nonzero_env_u64("SteamAppId").or_else(|| parse_nonzero_env_u64("STEAM_COMPAT_APP_ID"))
}

fn parse_nonzero_env_u64(key: &str) -> Option<u64> {
    env::var(key)
        .ok()
        .and_then(|val| val.trim().parse::<u64>().ok())
        .filter(|id| *id > 0)
}

fn run_explain(mut launch: LaunchArgs) -> ExitCode {
    let loaded = match load_config(&ConfigPaths::discover()) {
        Ok(loaded) => loaded,
        Err(err) => {
            eprintln!("rigg: {err}");
            return ExitCode::FAILURE;
        }
    };

    if launch.command.is_empty() {
        let needs_placeholder = match &launch.explicit_game {
            None => true,
            Some(game) => loaded
                .config
                .games
                .get(game)
                .is_some_and(|g| g.exe.is_none()),
        };
        if needs_placeholder {
            launch.command.push("<command>".to_owned());
        }
    }

    let req = to_plan_request(launch);
    let plan = match build_launch_plan(&loaded.config, &req) {
        Ok(plan) => plan,
        Err(err) => {
            eprintln!("rigg: {err}");
            return ExitCode::FAILURE;
        }
    };

    print_explain(&loaded.loaded_files, &plan);
    ExitCode::SUCCESS
}

fn run_launch(launch: LaunchArgs) -> ExitCode {
    let loaded = match load_config(&ConfigPaths::discover()) {
        Ok(loaded) => loaded,
        Err(err) => {
            eprintln!("rigg: {err}");
            return ExitCode::FAILURE;
        }
    };

    let req = to_plan_request(launch);
    let plan = match build_launch_plan(&loaded.config, &req) {
        Ok(plan) => plan,
        Err(err) => {
            eprintln!("rigg: {err}");
            return ExitCode::FAILURE;
        }
    };

    sync_plan_saves_before_launch(&plan);

    let log_path = prepare_optional_log(&plan);
    match execute_plan_with_log(&plan, log_path.as_deref()) {
        Ok(outcome) => {
            run_post_exit_save_backup(&loaded.config, &plan);
            for err in &outcome.companion_errors {
                eprintln!("rigg: {err}");
            }
            for err in &outcome.post_hook_errors {
                eprintln!("rigg: {err}");
            }
            let code = u8::try_from(outcome.exit_code).unwrap_or(1);
            ExitCode::from(code)
        }
        Err(err) => {
            report_engine_error(&err);
            ExitCode::FAILURE
        }
    }
}

fn report_engine_error(err: &EngineError) {
    eprintln!("rigg: {err}");
    if let EngineError::SpawnFailed {
        post_hook_errors, ..
    } = err
    {
        for hook_err in post_hook_errors {
            eprintln!("rigg: {hook_err}");
        }
    }
}

fn to_plan_request(launch: LaunchArgs) -> PlanRequest {
    PlanRequest {
        command: launch.command,
        explicit_game: launch.explicit_game,
        add_profiles: launch.add_profiles,
        remove_profiles: launch.remove_profiles,
        extra_env: launch.extra_env,
        steam_app_id: current_steam_app_id(),
        scope_id: Some(std::process::id().to_string()),
        default_prefix_dir: default_prefix_dir(),
        default_saves_dir: default_saves_dir(),
        launch_mode: if launch.saw_separator {
            LaunchMode::ExplicitCommand
        } else {
            LaunchMode::Standard
        },
        scope_name_override: None,
    }
}

fn print_explain(loaded_files: &[std::path::PathBuf], plan: &LaunchPlan) {
    println!("config files:");
    if loaded_files.is_empty() {
        println!("  (none)");
    } else {
        for path in loaded_files {
            println!("  - {}", path.display());
        }
    }

    println!(
        "matched game: {}",
        plan.matched_game.as_deref().unwrap_or("(none)")
    );
    println!(
        "active profiles: {}",
        if plan.active_profiles.is_empty() {
            "(none)".to_owned()
        } else {
            plan.active_profiles.join(", ")
        }
    );

    println!("command:");
    let mut full = vec![shell_quote(&plan.program)];
    full.extend(plan.args.iter().map(|arg| shell_quote(arg)));
    println!("  {}", full.join(" "));

    if let Some(dir) = &plan.working_dir {
        println!("working_dir: {dir}");
    }

    if !plan.env.is_empty() {
        println!("env:");
        for (key, value) in &plan.env {
            println!("  {key}={value}");
        }
    }

    if !plan.unset_env.is_empty() {
        println!("unset_env: {}", plan.unset_env.join(", "));
    }

    if !plan.deps.is_empty() {
        println!("deps: {}", plan.deps.join(", "));
    }

    if !plan.save_mounts.is_empty() {
        println!("saves:");
        for mount in &plan.save_mounts {
            println!("  - {} -> {}", mount.prefix_path, mount.external_path);
        }
    }

    if plan.save_backup {
        println!(
            "save_backup: true (ludusavi: {})",
            plan.ludusavi_name
                .as_deref()
                .or(plan.matched_game.as_deref())
                .unwrap_or("(unnamed)")
        );
    }

    if !plan.companions.is_empty() {
        println!("companions:");
        for companion in &plan.companions {
            let mut argv = vec![shell_quote(&companion.program)];
            argv.extend(companion.args.iter().map(|arg| shell_quote(arg)));
            println!(
                "  - {} (delay={}ms, kill_on_exit={}): {}",
                companion.name,
                companion.delay_ms,
                companion.kill_on_exit,
                argv.join(" ")
            );
        }
    }

    if !plan.pre_hooks.is_empty() {
        println!("pre_hooks:");
        for hook in &plan.pre_hooks {
            println!("  - {hook}");
        }
    }

    if !plan.post_hooks.is_empty() {
        println!("post_hooks:");
        for hook in &plan.post_hooks {
            println!("  - {hook}");
        }
    }

    if !plan.provenance.is_empty() {
        println!("provenance:");
        for entry in &plan.provenance {
            println!("  {} = {} ({})", entry.key, entry.value, entry.source);
        }
    }
}

fn shell_quote(arg: &str) -> String {
    let safe_bare = !arg.is_empty()
        && !arg.starts_with('=')
        && arg.bytes().all(|b| {
            b.is_ascii_alphanumeric()
                || matches!(b, b'/' | b'.' | b'-' | b'_' | b'=' | b':' | b'+' | b'@')
        });
    if safe_bare {
        return arg.to_owned();
    }
    if arg.bytes().any(|b| b.is_ascii_control()) {
        let mut out = String::from("$'");
        for ch in arg.chars() {
            match ch {
                '\\' => out.push_str("\\\\"),
                '\'' => out.push_str("\\'"),
                '\n' => out.push_str("\\n"),
                '\r' => out.push_str("\\r"),
                '\t' => out.push_str("\\t"),
                c if c.is_ascii_control() => {
                    const HEX: &[u8; 16] = b"0123456789abcdef";
                    let byte = u8::try_from(u32::from(c)).unwrap_or(0);
                    out.push_str("\\x");
                    out.push(char::from(
                        HEX.get(usize::from(byte >> 4)).copied().unwrap_or(b'0'),
                    ));
                    out.push(char::from(
                        HEX.get(usize::from(byte & 0x0f)).copied().unwrap_or(b'0'),
                    ));
                }
                c => out.push(c),
            }
        }
        out.push('\'');
        return out;
    }
    let escaped = arg.replace('\'', "'\\''");
    format!("'{escaped}'")
}
