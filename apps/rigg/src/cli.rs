//! Hand-rolled CLI argument parser for `rigg`.

use std::collections::BTreeMap;
use std::path::PathBuf;

use rigg_core::{ExecMode, ValidationMode};

/// Supported shells for `rigg completions <shell>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Shell {
    Bash,
    Zsh,
    Fish,
}

/// Shared launch options accepted by `run`, `explain`, and implicit wrap mode.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct LaunchArgs {
    pub(crate) explicit_game: Option<String>,
    pub(crate) add_profiles: Vec<String>,
    pub(crate) remove_profiles: Vec<String>,
    pub(crate) extra_env: BTreeMap<String, String>,
    pub(crate) command: Vec<String>,
    pub(crate) saw_separator: bool,
}

/// Subcommands under `rigg deps`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum DepsCommand {
    /// Interactive `fzf` picker (`rigg deps [game] [--install]`).
    Pick { game: Option<String>, install: bool },
    /// Directly add verbs (`rigg deps add <game> <verbs...> [--install]`).
    Add {
        game: String,
        verbs: Vec<String>,
        install: bool,
    },
    /// Remove verbs from `overrides.toml` (`rigg deps remove <game> <verbs...>`).
    Remove { game: String, verbs: Vec<String> },
    /// List resolved deps for a game (`rigg deps list <game>`).
    List { game: String },
    /// Install all resolved deps via `winetricks` (`rigg deps sync <game>`).
    Sync { game: String },
    /// Print the built-in curated verb catalog (`rigg deps catalog`).
    Catalog,
}

/// Subcommands under `rigg fixes`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum FixesCommand {
    /// List built-in committed game fix recipes.
    List,
    /// Show details of a built-in fix by slug or Steam AppID.
    Show { query: String },
    /// Apply a built-in fix into `~/.config/rigg/overrides.toml`.
    Apply {
        query: String,
        as_game: Option<String>,
    },
    /// Query Lutris's public API on demand for a game's launch fixes.
    Lookup {
        query: String,
        apply_as: Option<String>,
    },
}

/// Subcommands / options for `rigg logs`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct LogsArgs {
    pub(crate) game: Option<String>,
    pub(crate) list: bool,
    pub(crate) path_only: bool,
    pub(crate) tail_lines: Option<usize>,
}

/// Subcommands under `rigg saves`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum SavesCommand {
    /// List configured save mounts (all games or a specific game).
    List { game: Option<String> },
    /// Create/migrate external savegame symlinks for a game now.
    Link { game: String },
    /// Create a copy-on-write snapshot of a game's external saves.
    Snapshot { game: String },
    /// Run `ludusavi backup` for a game.
    Backup { game: String },
    /// Run `ludusavi restore` for a game.
    Restore { game: String },
}

/// Parsed top-level command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Command {
    Run(LaunchArgs),
    Explain {
        launch: LaunchArgs,
        steam_compat: bool,
    },
    SteamCompat {
        verb: String,
        command: Vec<String>,
    },
    Shell {
        game: String,
        launch: LaunchArgs,
    },
    Exec {
        game: String,
        target: String,
        extra_args: Vec<String>,
        mode: ExecMode,
        launch: LaunchArgs,
    },
    Deps(DepsCommand),
    Fixes(FixesCommand),
    Logs(LogsArgs),
    Saves(SavesCommand),
    ExportNix {
        game: Option<String>,
        file: Option<PathBuf>,
    },
    Validate {
        path: Option<PathBuf>,
        mode: ValidationMode,
    },
    Profiles,
    Runners,
    Games,
    Ps,
    Kill {
        query: String,
    },
    Completions(Shell),
    Skill,
    Help,
    Version,
}

/// Usage text printed for `--help`.
pub(crate) const USAGE: &str = "\
rigg - composable NixOS-native game runner

USAGE:
  rigg [OPTIONS] -- <COMMAND> [ARGS...]
  rigg [OPTIONS] <GAME|COMMAND> [ARGS...]
  rigg run [OPTIONS] -- <COMMAND> [ARGS...]
  rigg explain [--steam-compat] [OPTIONS] [-- <COMMAND> [ARGS...]]
  rigg steam-compat <VERB> [ARGS...]
  rigg shell <GAME> [OPTIONS] [-- <COMMAND> [ARGS...]]
  rigg exec <GAME> [--in-prefix|--native] [OPTIONS] [--] <COMPANION|EXE> [ARGS...]
  rigg deps [GAME] [--install]
  rigg deps pick [GAME] [--install]
  rigg deps add <GAME> <VERB...> [--install]
  rigg deps remove <GAME> <VERB...>
  rigg deps list <GAME>
  rigg deps sync <GAME>
  rigg deps catalog
  rigg fixes list
  rigg fixes show <SLUG|APPID>
  rigg fixes apply <SLUG|APPID> [--as <GAME>]
  rigg fixes lookup <QUERY> [--apply <GAME>]
  rigg logs [GAME] [--list] [--path] [-n <LINES>]
  rigg saves list [GAME]
  rigg saves link|snapshot|backup|restore <GAME>
  rigg export-nix [GAME] [--file <PATH>]
  rigg validate [--partial] [PATH]
  rigg profiles
  rigg runners
  rigg games
  rigg ps
  rigg kill <scope-or-query>
  rigg completions <bash|zsh|fish>
  rigg --skill

LAUNCH OPTIONS:
  +<profile>            Enable a named profile for this launch
  -<profile>            Disable a default or game profile for this launch
  --game <name>         Force a specific game entry from config
  --env <KEY=VALUE>     Set an environment variable for this launch

NOTES:
  Use `--` before a command whose name matches a subcommand or configured game.

EXAMPLES:
  Steam launch options:   rigg %command%
  Toggle profiles:        rigg +hdr -mangohud -- %command%
  Inspect launch plan:    rigg explain +hdr -- /path/to/game";

/// Parses CLI arguments (excluding argv[0]).
pub(crate) fn parse_args(args: &[String]) -> Result<Command, String> {
    let Some(first) = args.first().map(String::as_str) else {
        return Ok(Command::Help);
    };

    match first {
        "-h" | "--help" | "help" => Ok(Command::Help),
        "-V" | "--version" | "version" => {
            parse_no_args("version", args.get(1..).unwrap_or(&[]), Command::Version)
        }
        "--skill" => parse_no_args("--skill", args.get(1..).unwrap_or(&[]), Command::Skill),
        "run" => parse_run(args.get(1..).unwrap_or(&[])),
        "explain" => parse_explain(args.get(1..).unwrap_or(&[])),
        "steam-compat" => parse_steam_compat(args.get(1..).unwrap_or(&[])),
        "shell" => parse_shell(args.get(1..).unwrap_or(&[])),
        "exec" => parse_exec(args.get(1..).unwrap_or(&[])),
        "deps" => parse_deps(args.get(1..).unwrap_or(&[])),
        "fixes" => parse_fixes(args.get(1..).unwrap_or(&[])),
        "logs" => parse_logs(args.get(1..).unwrap_or(&[])),
        "saves" => parse_saves(args.get(1..).unwrap_or(&[])),
        "export-nix" => parse_export_nix(args.get(1..).unwrap_or(&[])),
        "validate" => parse_validate(args.get(1..).unwrap_or(&[])),
        "profiles" => parse_no_args("profiles", args.get(1..).unwrap_or(&[]), Command::Profiles),
        "runners" => parse_no_args("runners", args.get(1..).unwrap_or(&[]), Command::Runners),
        "games" => parse_no_args("games", args.get(1..).unwrap_or(&[]), Command::Games),
        "ps" => parse_no_args("ps", args.get(1..).unwrap_or(&[]), Command::Ps),
        "kill" => parse_kill(args.get(1..).unwrap_or(&[])),
        "completions" => parse_completions(args.get(1..).unwrap_or(&[])),
        _ => parse_run(args),
    }
}

fn is_help_flag(arg: &str) -> bool {
    arg == "-h" || arg == "--help"
}

fn parse_no_args(name: &str, args: &[String], cmd: Command) -> Result<Command, String> {
    match args {
        [] => Ok(cmd),
        [flag] if is_help_flag(flag) => Ok(Command::Help),
        _ => Err(format!("`rigg {name}` takes no arguments")),
    }
}

fn parse_kill(args: &[String]) -> Result<Command, String> {
    match args {
        [flag] if is_help_flag(flag) => Ok(Command::Help),
        [query] if !query.starts_with('-') => Ok(Command::Kill {
            query: query.clone(),
        }),
        [flag] => Err(format!("unknown flag `{flag}` for `rigg kill`")),
        _ => Err("usage: rigg kill <scope-or-query>".to_owned()),
    }
}

fn parse_run(args: &[String]) -> Result<Command, String> {
    if args.first().is_some_and(|a| is_help_flag(a)) {
        return Ok(Command::Help);
    }
    match parse_launch_args(args)? {
        Some(launch) => Ok(Command::Run(launch)),
        None => Ok(Command::Help),
    }
}

fn parse_explain(args: &[String]) -> Result<Command, String> {
    let mut parsed = LaunchArgs::default();
    let mut steam_compat = false;
    let mut idx = 0;

    while let Some(arg) = args.get(idx) {
        if is_help_flag(arg) {
            return Ok(Command::Help);
        }
        if arg == "--" {
            parsed.saw_separator = true;
            parsed
                .command
                .extend(args.get(idx + 1..).unwrap_or(&[]).iter().cloned());
            break;
        }
        if arg == "--steam-compat" {
            steam_compat = true;
            idx += 1;
            continue;
        }
        if let Some(step) = consume_common_launch_flag(args, idx, &mut parsed)? {
            idx += step;
            continue;
        }
        if arg.starts_with("--") {
            return Err(format!(
                "unknown flag `{arg}` (use `--` before the target command)"
            ));
        }

        parsed
            .command
            .extend(args.get(idx..).unwrap_or(&[]).iter().cloned());
        break;
    }

    Ok(Command::Explain {
        launch: parsed,
        steam_compat,
    })
}

fn parse_steam_compat(args: &[String]) -> Result<Command, String> {
    if args.first().is_some_and(|a| is_help_flag(a)) {
        return Ok(Command::Help);
    }
    let Some((verb, command)) = args.split_first() else {
        return Err("usage: rigg steam-compat <VERB> [ARGS...]".to_owned());
    };
    Ok(Command::SteamCompat {
        verb: verb.clone(),
        command: command.to_vec(),
    })
}

fn parse_logs(args: &[String]) -> Result<Command, String> {
    let mut parsed = LogsArgs::default();
    let mut idx = 0;
    while let Some(arg) = args.get(idx) {
        if is_help_flag(arg) {
            return Ok(Command::Help);
        }
        if arg == "--list" || arg == "-l" {
            parsed.list = true;
            idx += 1;
        } else if arg == "--path" {
            parsed.path_only = true;
            idx += 1;
        } else if arg == "-n" || arg == "--lines" {
            let Some(val) = args.get(idx + 1) else {
                return Err(format!("{arg} requires a line count"));
            };
            let n = val
                .parse::<usize>()
                .map_err(|err| format!("invalid line count `{val}`: {err}"))?;
            parsed.tail_lines = Some(n);
            idx += 2;
        } else if let Some(val) = arg.strip_prefix("--lines=") {
            let n = val
                .parse::<usize>()
                .map_err(|err| format!("invalid line count `{val}`: {err}"))?;
            parsed.tail_lines = Some(n);
            idx += 1;
        } else if arg.starts_with('-') {
            return Err(format!("unknown flag `{arg}` for `rigg logs`"));
        } else if parsed.game.is_none() {
            parsed.game = Some(arg.clone());
            idx += 1;
        } else {
            return Err("usage: rigg logs [GAME] [--list] [--path] [-n <LINES>]".to_owned());
        }
    }
    Ok(Command::Logs(parsed))
}

fn parse_saves(args: &[String]) -> Result<Command, String> {
    let Some(first) = args.first().map(String::as_str) else {
        return Ok(Command::Saves(SavesCommand::List { game: None }));
    };
    if is_help_flag(first) {
        return Ok(Command::Help);
    }
    let rest = args.get(1..).unwrap_or(&[]);
    match first {
        "list" => match rest {
            [] => Ok(Command::Saves(SavesCommand::List { game: None })),
            [flag] if is_help_flag(flag) => Ok(Command::Help),
            [game] if !game.starts_with('-') => Ok(Command::Saves(SavesCommand::List {
                game: Some(game.clone()),
            })),
            _ => Err("usage: rigg saves list [GAME]".to_owned()),
        },
        "link" => parse_saves_single_game("link", rest, |game| SavesCommand::Link { game }),
        "snapshot" => {
            parse_saves_single_game("snapshot", rest, |game| SavesCommand::Snapshot { game })
        }
        "backup" => parse_saves_single_game("backup", rest, |game| SavesCommand::Backup { game }),
        "restore" => {
            parse_saves_single_game("restore", rest, |game| SavesCommand::Restore { game })
        }
        other => Err(format!(
            "unknown `rigg saves` subcommand `{other}` (expected list, link, snapshot, backup, or restore)"
        )),
    }
}

fn parse_saves_single_game(
    subcmd: &str,
    args: &[String],
    build: fn(String) -> SavesCommand,
) -> Result<Command, String> {
    match args {
        [flag] if is_help_flag(flag) => Ok(Command::Help),
        [game] if !game.starts_with('-') => Ok(Command::Saves(build(game.clone()))),
        [flag] => Err(format!("unknown flag `{flag}` for `rigg saves {subcmd}`")),
        _ => Err(format!("usage: rigg saves {subcmd} <GAME>")),
    }
}

fn parse_fixes(args: &[String]) -> Result<Command, String> {
    let Some(first) = args.first().map(String::as_str) else {
        return Ok(Command::Fixes(FixesCommand::List));
    };
    if is_help_flag(first) {
        return Ok(Command::Help);
    }
    let rest = args.get(1..).unwrap_or(&[]);
    match first {
        "list" => parse_no_args("fixes list", rest, Command::Fixes(FixesCommand::List)),
        "show" => match rest {
            [flag] if is_help_flag(flag) => Ok(Command::Help),
            [query] if !query.starts_with('-') => Ok(Command::Fixes(FixesCommand::Show {
                query: query.clone(),
            })),
            _ => Err("usage: rigg fixes show <SLUG|APPID>".to_owned()),
        },
        "apply" => parse_fixes_apply(rest),
        "lookup" => parse_fixes_lookup(rest),
        other => Err(format!(
            "unknown `rigg fixes` subcommand `{other}` (expected list, show, apply, or lookup)"
        )),
    }
}

fn parse_fixes_apply(args: &[String]) -> Result<Command, String> {
    let mut query = None;
    let mut as_game = None;
    let mut idx = 0;
    while let Some(arg) = args.get(idx) {
        if is_help_flag(arg) {
            return Ok(Command::Help);
        }
        if arg == "--as" {
            let Some(name) = args.get(idx + 1) else {
                return Err("--as requires a game name".to_owned());
            };
            if name.is_empty() || name.starts_with('-') {
                return Err("--as requires a non-empty game name".to_owned());
            }
            as_game = Some(name.clone());
            idx += 2;
        } else if let Some(name) = arg.strip_prefix("--as=") {
            if name.is_empty() || name.starts_with('-') {
                return Err("--as requires a non-empty game name".to_owned());
            }
            as_game = Some(name.to_owned());
            idx += 1;
        } else if arg.starts_with('-') {
            return Err(format!("unknown flag `{arg}` for `rigg fixes apply`"));
        } else if query.is_none() {
            query = Some(arg.clone());
            idx += 1;
        } else {
            return Err("usage: rigg fixes apply <SLUG|APPID> [--as <GAME>]".to_owned());
        }
    }
    let Some(query) = query else {
        return Err("usage: rigg fixes apply <SLUG|APPID> [--as <GAME>]".to_owned());
    };
    Ok(Command::Fixes(FixesCommand::Apply { query, as_game }))
}

fn parse_fixes_lookup(args: &[String]) -> Result<Command, String> {
    let mut query_parts = Vec::new();
    let mut apply_as = None;
    let mut idx = 0;
    while let Some(arg) = args.get(idx) {
        if is_help_flag(arg) {
            return Ok(Command::Help);
        }
        if arg == "--apply" {
            let Some(name) = args.get(idx + 1) else {
                return Err("--apply requires a game name".to_owned());
            };
            if name.is_empty() || name.starts_with('-') {
                return Err("--apply requires a non-empty game name".to_owned());
            }
            apply_as = Some(name.clone());
            idx += 2;
        } else if let Some(name) = arg.strip_prefix("--apply=") {
            if name.is_empty() || name.starts_with('-') {
                return Err("--apply requires a non-empty game name".to_owned());
            }
            apply_as = Some(name.to_owned());
            idx += 1;
        } else if arg.starts_with('-') {
            return Err(format!("unknown flag `{arg}` for `rigg fixes lookup`"));
        } else {
            query_parts.push(arg.clone());
            idx += 1;
        }
    }
    if query_parts.is_empty() {
        return Err("usage: rigg fixes lookup <QUERY> [--apply <GAME>]".to_owned());
    }
    Ok(Command::Fixes(FixesCommand::Lookup {
        query: query_parts.join(" "),
        apply_as,
    }))
}

fn parse_deps(args: &[String]) -> Result<Command, String> {
    let Some(first) = args.first().map(String::as_str) else {
        return Ok(Command::Deps(DepsCommand::Pick {
            game: None,
            install: false,
        }));
    };

    if is_help_flag(first) {
        return Ok(Command::Help);
    }

    match first {
        "catalog" => parse_no_args(
            "deps catalog",
            args.get(1..).unwrap_or(&[]),
            Command::Deps(DepsCommand::Catalog),
        ),
        "list" => parse_deps_single_game("list", args.get(1..).unwrap_or(&[]), |game| {
            DepsCommand::List { game }
        }),
        "sync" => parse_deps_single_game("sync", args.get(1..).unwrap_or(&[]), |game| {
            DepsCommand::Sync { game }
        }),
        "add" => parse_deps_add(args.get(1..).unwrap_or(&[])),
        "remove" | "rm" => parse_deps_remove(args.get(1..).unwrap_or(&[])),
        "pick" => parse_deps_pick(args.get(1..).unwrap_or(&[])),
        _ => parse_deps_pick(args),
    }
}

fn parse_deps_single_game(
    subcmd: &str,
    args: &[String],
    build: fn(String) -> DepsCommand,
) -> Result<Command, String> {
    match args {
        [flag] if is_help_flag(flag) => Ok(Command::Help),
        [game] if !game.starts_with('-') => Ok(Command::Deps(build(game.clone()))),
        [flag] => Err(format!("unknown flag `{flag}` for `rigg deps {subcmd}`")),
        _ => Err(format!("usage: rigg deps {subcmd} <GAME>")),
    }
}

fn parse_deps_pick(args: &[String]) -> Result<Command, String> {
    let mut game = None;
    let mut install = false;
    for arg in args {
        if is_help_flag(arg) {
            return Ok(Command::Help);
        }
        if arg == "--install" || arg == "-i" {
            install = true;
        } else if arg.starts_with('-') {
            return Err(format!("unknown flag `{arg}` for `rigg deps`"));
        } else if game.is_none() {
            game = Some(arg.clone());
        } else {
            return Err("usage: rigg deps [GAME] [--install]".to_owned());
        }
    }
    Ok(Command::Deps(DepsCommand::Pick { game, install }))
}

fn parse_deps_add(args: &[String]) -> Result<Command, String> {
    let mut install = false;
    let mut positional = Vec::new();
    for arg in args {
        if is_help_flag(arg) {
            return Ok(Command::Help);
        }
        if arg == "--install" || arg == "-i" {
            install = true;
        } else if arg.starts_with('-') {
            return Err(format!("unknown flag `{arg}` for `rigg deps add`"));
        } else {
            positional.push(arg.clone());
        }
    }
    let Some((game, verbs)) = positional.split_first() else {
        return Err("usage: rigg deps add <GAME> <VERB...> [--install]".to_owned());
    };
    if verbs.is_empty() {
        return Err("usage: rigg deps add <GAME> <VERB...> [--install]".to_owned());
    }
    Ok(Command::Deps(DepsCommand::Add {
        game: game.clone(),
        verbs: verbs.to_vec(),
        install,
    }))
}

fn parse_deps_remove(args: &[String]) -> Result<Command, String> {
    let mut positional = Vec::new();
    for arg in args {
        if is_help_flag(arg) {
            return Ok(Command::Help);
        }
        if arg.starts_with('-') {
            return Err(format!("unknown flag `{arg}` for `rigg deps remove`"));
        }
        positional.push(arg.clone());
    }
    let Some((game, verbs)) = positional.split_first() else {
        return Err("usage: rigg deps remove <GAME> <VERB...>".to_owned());
    };
    if verbs.is_empty() {
        return Err("usage: rigg deps remove <GAME> <VERB...>".to_owned());
    }
    Ok(Command::Deps(DepsCommand::Remove {
        game: game.clone(),
        verbs: verbs.to_vec(),
    }))
}

fn parse_exec(args: &[String]) -> Result<Command, String> {
    if args.first().is_some_and(|a| is_help_flag(a)) {
        return Ok(Command::Help);
    }
    let Some((game, rest)) = args.split_first() else {
        return Err(
            "usage: rigg exec <GAME> [--in-prefix|--native] [OPTIONS] [--] <COMPANION|EXE> [ARGS...]"
                .to_owned(),
        );
    };
    if game.starts_with('-') {
        return Err(format!(
            "expected <GAME> before `{game}` in `rigg exec <GAME> ...`"
        ));
    }

    let mut mode = ExecMode::Auto;
    let mut parsed = LaunchArgs::default();
    let mut idx = 0;

    while let Some(arg) = rest.get(idx) {
        if is_help_flag(arg) {
            return Ok(Command::Help);
        }
        if arg == "--" {
            parsed.saw_separator = true;
            parsed
                .command
                .extend(rest.get(idx + 1..).unwrap_or(&[]).iter().cloned());
            break;
        }
        if arg == "--native" {
            mode = ExecMode::Native;
            idx += 1;
            continue;
        }
        if arg == "--in-prefix" {
            mode = ExecMode::InPrefix;
            idx += 1;
            continue;
        }
        if arg == "--game" || arg.starts_with("--game=") {
            return Err("`rigg exec` already takes <GAME> positionally; omit `--game`".to_owned());
        }
        if let Some(step) = consume_common_launch_flag(rest, idx, &mut parsed)? {
            idx += step;
            continue;
        }
        if arg.starts_with("--") {
            return Err(format!(
                "unknown flag `{arg}` for `rigg exec` (use `--` before target args)"
            ));
        }

        parsed
            .command
            .extend(rest.get(idx..).unwrap_or(&[]).iter().cloned());
        break;
    }

    let command = std::mem::take(&mut parsed.command);
    let Some((target, extra_args)) = command.split_first() else {
        return Err(
            "usage: rigg exec <GAME> [--in-prefix|--native] [OPTIONS] [--] <COMPANION|EXE> [ARGS...]"
                .to_owned(),
        );
    };

    Ok(Command::Exec {
        game: game.clone(),
        target: target.clone(),
        extra_args: extra_args.to_vec(),
        mode,
        launch: parsed,
    })
}

fn parse_shell(args: &[String]) -> Result<Command, String> {
    if args.first().is_some_and(|a| is_help_flag(a)) {
        return Ok(Command::Help);
    }
    let Some((game, rest)) = args.split_first() else {
        return Err("usage: rigg shell <GAME> [OPTIONS] [-- <COMMAND> [ARGS...]]".to_owned());
    };
    if game.starts_with('-') {
        return Err(format!(
            "expected <GAME> before `{game}` in `rigg shell <GAME> ...`"
        ));
    }
    if rest.first().is_some_and(|a| is_help_flag(a)) {
        return Ok(Command::Help);
    }
    let Some(launch) = parse_launch_args(rest)? else {
        return Ok(Command::Help);
    };
    if launch.explicit_game.is_some() {
        return Err("`rigg shell` already takes <GAME> positionally; omit `--game`".to_owned());
    }
    Ok(Command::Shell {
        game: game.clone(),
        launch,
    })
}

fn parse_export_nix(args: &[String]) -> Result<Command, String> {
    let mut game = None;
    let mut file = None;
    let mut idx = 0;

    while let Some(arg) = args.get(idx) {
        if is_help_flag(arg) {
            return Ok(Command::Help);
        }
        if arg == "--file" {
            let Some(path) = args.get(idx + 1) else {
                return Err("--file requires a path".to_owned());
            };
            if path.is_empty() || path.starts_with('-') {
                return Err("--file requires a non-empty path".to_owned());
            }
            file = Some(PathBuf::from(path));
            idx += 2;
        } else if let Some(path) = arg.strip_prefix("--file=") {
            if path.is_empty() || path.starts_with('-') {
                return Err("--file requires a non-empty path".to_owned());
            }
            file = Some(PathBuf::from(path));
            idx += 1;
        } else if arg.starts_with('-') {
            return Err(format!("unknown flag `{arg}` for `rigg export-nix`"));
        } else if game.is_none() {
            game = Some(arg.clone());
            idx += 1;
        } else {
            return Err("usage: rigg export-nix [GAME] [--file <PATH>]".to_owned());
        }
    }

    Ok(Command::ExportNix { game, file })
}

fn parse_validate(args: &[String]) -> Result<Command, String> {
    let mut mode = ValidationMode::Full;
    let mut path = None;
    for arg in args {
        if is_help_flag(arg) {
            return Ok(Command::Help);
        }
        if arg == "--partial" {
            mode = ValidationMode::Partial;
        } else if arg.starts_with('-') {
            return Err(format!("unknown flag `{arg}` for `rigg validate`"));
        } else if path.is_none() {
            path = Some(PathBuf::from(arg));
        } else {
            return Err("usage: rigg validate [--partial] [PATH]".to_owned());
        }
    }
    Ok(Command::Validate { path, mode })
}

fn parse_completions(args: &[String]) -> Result<Command, String> {
    if args.first().is_some_and(|a| is_help_flag(a)) {
        return Ok(Command::Help);
    }
    let [shell] = args else {
        return Err("usage: rigg completions <bash|zsh|fish>".to_owned());
    };
    match shell.as_str() {
        "bash" => Ok(Command::Completions(Shell::Bash)),
        "zsh" => Ok(Command::Completions(Shell::Zsh)),
        "fish" => Ok(Command::Completions(Shell::Fish)),
        other => Err(format!(
            "unsupported shell `{other}` (expected bash, zsh, or fish)"
        )),
    }
}

fn parse_launch_args(args: &[String]) -> Result<Option<LaunchArgs>, String> {
    let mut parsed = LaunchArgs::default();
    let mut idx = 0;

    while let Some(arg) = args.get(idx) {
        if is_help_flag(arg) {
            return Ok(None);
        }
        if arg == "--" {
            parsed.saw_separator = true;
            parsed
                .command
                .extend(args.get(idx + 1..).unwrap_or(&[]).iter().cloned());
            break;
        }
        if let Some(step) = consume_common_launch_flag(args, idx, &mut parsed)? {
            idx += step;
            continue;
        }
        if arg.starts_with("--") {
            return Err(format!(
                "unknown flag `{arg}` (use `--` before the target command)"
            ));
        }

        // First non-flag token starts the wrapped command (enables `rigg %command%`).
        parsed
            .command
            .extend(args.get(idx..).unwrap_or(&[]).iter().cloned());
        break;
    }

    Ok(Some(parsed))
}

fn consume_common_launch_flag(
    args: &[String],
    idx: usize,
    parsed: &mut LaunchArgs,
) -> Result<Option<usize>, String> {
    let Some(arg) = args.get(idx) else {
        return Ok(None);
    };

    if arg == "--game" {
        let Some(name) = args.get(idx + 1) else {
            return Err("--game requires a value".to_owned());
        };
        if name.is_empty() || name.starts_with('-') {
            return Err("--game requires a non-empty value".to_owned());
        }
        parsed.explicit_game = Some(name.clone());
        return Ok(Some(2));
    }
    if let Some(name) = arg.strip_prefix("--game=") {
        if name.is_empty() || name.starts_with('-') {
            return Err("--game requires a non-empty value".to_owned());
        }
        parsed.explicit_game = Some(name.to_owned());
        return Ok(Some(1));
    }
    if arg == "--env" {
        let Some(pair) = args.get(idx + 1) else {
            return Err("--env requires KEY=VALUE".to_owned());
        };
        insert_env_pair(&mut parsed.extra_env, pair)?;
        return Ok(Some(2));
    }
    if let Some(pair) = arg.strip_prefix("--env=") {
        insert_env_pair(&mut parsed.extra_env, pair)?;
        return Ok(Some(1));
    }
    if let Some(profile) = arg.strip_prefix('+')
        && !profile.is_empty()
    {
        parsed.add_profiles.push(profile.to_owned());
        return Ok(Some(1));
    }
    if let Some(profile) = arg.strip_prefix('-')
        && !profile.is_empty()
        && !profile.starts_with('-')
    {
        parsed.remove_profiles.push(profile.to_owned());
        return Ok(Some(1));
    }

    Ok(None)
}

fn insert_env_pair(map: &mut BTreeMap<String, String>, pair: &str) -> Result<(), String> {
    let Some((key, value)) = pair.split_once('=') else {
        return Err(format!("invalid --env value `{pair}` (expected KEY=VALUE)"));
    };
    if key.is_empty() {
        return Err(format!("invalid --env value `{pair}` (empty key)"));
    }
    map.insert(key.to_owned(), value.to_owned());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(items: &[&str]) -> Vec<String> {
        items.iter().map(|item| (*item).to_owned()).collect()
    }

    #[test]
    fn parses_implicit_steam_wrap_command() {
        let cmd = parse_args(&s(&["/usr/bin/reaper", "SteamLaunch", "--", "game.exe"])).unwrap();
        assert_eq!(
            cmd,
            Command::Run(LaunchArgs {
                command: s(&["/usr/bin/reaper", "SteamLaunch", "--", "game.exe"]),
                ..LaunchArgs::default()
            })
        );
    }

    #[test]
    fn parses_profile_toggles_and_env() {
        let cmd = parse_args(&s(&[
            "explain",
            "+hdr",
            "-mangohud",
            "--game",
            "elden-ring",
            "--env",
            "PROTON_LOG=1",
            "--",
            "game.exe",
            "--fullscreen",
        ]))
        .unwrap();

        assert_eq!(
            cmd,
            Command::Explain {
                launch: LaunchArgs {
                    explicit_game: Some("elden-ring".into()),
                    add_profiles: s(&["hdr"]),
                    remove_profiles: s(&["mangohud"]),
                    extra_env: BTreeMap::from([("PROTON_LOG".into(), "1".into())]),
                    command: s(&["game.exe", "--fullscreen"]),
                    saw_separator: true,
                },
                steam_compat: false,
            }
        );
    }

    #[test]
    fn exec_does_not_strip_flags_after_target_exe() {
        let cmd = parse_args(&s(&["exec", "skyrim", "tool.exe", "--native"])).unwrap();
        assert_eq!(
            cmd,
            Command::Exec {
                game: "skyrim".into(),
                target: "tool.exe".into(),
                extra_args: s(&["--native"]),
                mode: ExecMode::Auto,
                launch: LaunchArgs::default(),
            }
        );
    }

    #[test]
    fn rejects_empty_game_and_file_values() {
        assert!(parse_args(&s(&["run", "--game", "", "--", "sh"])).is_err());
        assert!(parse_args(&s(&["run", "--game", "--help"])).is_err());
        assert!(parse_args(&s(&["export-nix", "--file", ""])).is_err());
        assert!(parse_args(&s(&["--skill", "extra"])).is_err());
    }

    #[test]
    fn parses_saves_logs_fixes_and_help_after_profiles() {
        assert_eq!(
            parse_args(&s(&["saves", "list", "elden-ring"])).unwrap(),
            Command::Saves(SavesCommand::List {
                game: Some("elden-ring".into()),
            })
        );
        assert_eq!(
            parse_args(&s(&["saves", "snapshot", "elden-ring"])).unwrap(),
            Command::Saves(SavesCommand::Snapshot {
                game: "elden-ring".into(),
            })
        );
        assert_eq!(
            parse_args(&s(&["saves", "backup", "elden-ring"])).unwrap(),
            Command::Saves(SavesCommand::Backup {
                game: "elden-ring".into(),
            })
        );
        assert_eq!(
            parse_args(&s(&["logs", "elden-ring", "-n", "50"])).unwrap(),
            Command::Logs(LogsArgs {
                game: Some("elden-ring".into()),
                list: false,
                path_only: false,
                tail_lines: Some(50),
            })
        );
        assert_eq!(
            parse_args(&s(&["fixes", "apply", "cs2", "--as", "cs"])).unwrap(),
            Command::Fixes(FixesCommand::Apply {
                query: "cs2".into(),
                as_game: Some("cs".into()),
            })
        );
        assert_eq!(
            parse_args(&s(&["run", "+hdr", "-h"])).unwrap(),
            Command::Help
        );
        assert_eq!(
            parse_args(&s(&["shell", "elden-ring", "+hdr", "--help"])).unwrap(),
            Command::Help
        );
        assert_eq!(parse_args(&s(&["--skill"])).unwrap(), Command::Skill);
    }
}
