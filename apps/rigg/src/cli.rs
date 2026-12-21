//! Hand-rolled CLI argument parser for `rigg`.

use std::collections::BTreeMap;
use std::path::PathBuf;

use rigg_core::ExecMode;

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
    ExportNix {
        game: Option<String>,
        file: Option<PathBuf>,
    },
    Validate {
        path: Option<PathBuf>,
    },
    Profiles,
    Runners,
    Games,
    Ps,
    Kill {
        query: String,
    },
    Completions(Shell),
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
  rigg exec <GAME> [--in-prefix|--native] [OPTIONS] <COMPANION|EXE> [ARGS...]
  rigg deps [GAME] [--install]
  rigg deps add <GAME> <VERB...> [--install]
  rigg deps remove <GAME> <VERB...>
  rigg deps list <GAME>
  rigg deps sync <GAME>
  rigg deps catalog
  rigg export-nix [GAME] [--file <PATH>]
  rigg validate [PATH]
  rigg profiles
  rigg runners
  rigg games
  rigg ps
  rigg kill <scope-or-query>
  rigg completions <bash|zsh|fish>

LAUNCH OPTIONS:
  +<profile>            Enable a named profile for this launch
  -<profile>            Disable a default or game profile for this launch
  --game <name>         Force a specific game entry from config
  --env <KEY=VALUE>     Set an environment variable for this launch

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
        "-V" | "--version" | "version" => Ok(Command::Version),
        "run" => Ok(Command::Run(parse_launch_args(
            args.get(1..).unwrap_or(&[]),
        )?)),
        "explain" => parse_explain(args.get(1..).unwrap_or(&[])),
        "steam-compat" => parse_steam_compat(args.get(1..).unwrap_or(&[])),
        "shell" => parse_shell(args.get(1..).unwrap_or(&[])),
        "exec" => parse_exec(args.get(1..).unwrap_or(&[])),
        "deps" => parse_deps(args.get(1..).unwrap_or(&[])),
        "export-nix" => parse_export_nix(args.get(1..).unwrap_or(&[])),
        "validate" => parse_validate(args.get(1..).unwrap_or(&[])),
        "profiles" => {
            if args.len() > 1 {
                return Err("`rigg profiles` takes no arguments".to_owned());
            }
            Ok(Command::Profiles)
        }
        "runners" => {
            if args.len() > 1 {
                return Err("`rigg runners` takes no arguments".to_owned());
            }
            Ok(Command::Runners)
        }
        "games" => {
            if args.len() > 1 {
                return Err("`rigg games` takes no arguments".to_owned());
            }
            Ok(Command::Games)
        }
        "ps" => {
            if args.len() > 1 {
                return Err("`rigg ps` takes no arguments".to_owned());
            }
            Ok(Command::Ps)
        }
        "kill" => {
            let [query] = args.get(1..).unwrap_or(&[]) else {
                return Err("usage: rigg kill <scope-or-query>".to_owned());
            };
            Ok(Command::Kill {
                query: query.clone(),
            })
        }
        "completions" => parse_completions(args.get(1..).unwrap_or(&[])),
        _ => Ok(Command::Run(parse_launch_args(args)?)),
    }
}

fn parse_explain(args: &[String]) -> Result<Command, String> {
    let mut steam_compat = false;
    let mut rest = Vec::new();
    let mut after_sep = false;

    for arg in args {
        if after_sep {
            rest.push(arg.clone());
            continue;
        }
        if arg == "--" {
            after_sep = true;
            rest.push(arg.clone());
        } else if arg == "--steam-compat" {
            steam_compat = true;
        } else {
            rest.push(arg.clone());
        }
    }

    Ok(Command::Explain {
        launch: parse_launch_args(&rest)?,
        steam_compat,
    })
}

fn parse_steam_compat(args: &[String]) -> Result<Command, String> {
    let Some((verb, command)) = args.split_first() else {
        return Err("usage: rigg steam-compat <VERB> [ARGS...]".to_owned());
    };
    Ok(Command::SteamCompat {
        verb: verb.clone(),
        command: command.to_vec(),
    })
}

fn parse_deps(args: &[String]) -> Result<Command, String> {
    let Some(first) = args.first().map(String::as_str) else {
        return Ok(Command::Deps(DepsCommand::Pick {
            game: None,
            install: false,
        }));
    };

    match first {
        "catalog" => {
            if args.len() > 1 {
                return Err("`rigg deps catalog` takes no arguments".to_owned());
            }
            Ok(Command::Deps(DepsCommand::Catalog))
        }
        "list" => {
            let [game] = args.get(1..).unwrap_or(&[]) else {
                return Err("usage: rigg deps list <GAME>".to_owned());
            };
            Ok(Command::Deps(DepsCommand::List { game: game.clone() }))
        }
        "sync" => {
            let [game] = args.get(1..).unwrap_or(&[]) else {
                return Err("usage: rigg deps sync <GAME>".to_owned());
            };
            Ok(Command::Deps(DepsCommand::Sync { game: game.clone() }))
        }
        "add" => parse_deps_add(args.get(1..).unwrap_or(&[])),
        "remove" | "rm" => parse_deps_remove(args.get(1..).unwrap_or(&[])),
        "pick" => parse_deps_pick(args.get(1..).unwrap_or(&[])),
        _ => parse_deps_pick(args),
    }
}

fn parse_deps_pick(args: &[String]) -> Result<Command, String> {
    let mut game = None;
    let mut install = false;
    for arg in args {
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
    let Some((game, verbs)) = args.split_first() else {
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
    let Some((game, rest)) = args.split_first() else {
        return Err(
            "usage: rigg exec <GAME> [--in-prefix|--native] [OPTIONS] <COMPANION|EXE> [ARGS...]"
                .to_owned(),
        );
    };
    let mut mode = ExecMode::Auto;
    let mut filtered = Vec::new();
    let mut after_sep = false;

    for arg in rest {
        if after_sep {
            filtered.push(arg.clone());
            continue;
        }
        if arg == "--" {
            after_sep = true;
            filtered.push(arg.clone());
        } else if arg == "--native" {
            mode = ExecMode::Native;
        } else if arg == "--in-prefix" {
            mode = ExecMode::InPrefix;
        } else {
            filtered.push(arg.clone());
        }
    }

    let mut launch = parse_launch_args(&filtered)?;
    let command = std::mem::take(&mut launch.command);
    let Some((target, extra_args)) = command.split_first() else {
        return Err(
            "usage: rigg exec <GAME> [--in-prefix|--native] [OPTIONS] <COMPANION|EXE> [ARGS...]"
                .to_owned(),
        );
    };

    Ok(Command::Exec {
        game: game.clone(),
        target: target.clone(),
        extra_args: extra_args.to_vec(),
        mode,
        launch,
    })
}

fn parse_shell(args: &[String]) -> Result<Command, String> {
    let Some((game, rest)) = args.split_first() else {
        return Err("usage: rigg shell <GAME> [OPTIONS] [-- <COMMAND> [ARGS...]]".to_owned());
    };
    let launch = parse_launch_args(rest)?;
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
        if arg == "--file" {
            let Some(path) = args.get(idx + 1) else {
                return Err("--file requires a path".to_owned());
            };
            file = Some(PathBuf::from(path));
            idx += 2;
        } else if let Some(path) = arg.strip_prefix("--file=") {
            if path.is_empty() {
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
    match args {
        [] => Ok(Command::Validate { path: None }),
        [path] => Ok(Command::Validate {
            path: Some(PathBuf::from(path)),
        }),
        _ => Err("usage: rigg validate [PATH]".to_owned()),
    }
}

fn parse_completions(args: &[String]) -> Result<Command, String> {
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

fn parse_launch_args(args: &[String]) -> Result<LaunchArgs, String> {
    let mut parsed = LaunchArgs::default();
    let mut idx = 0;

    while let Some(arg) = args.get(idx) {
        if arg == "--" {
            parsed
                .command
                .extend(args.get(idx + 1..).unwrap_or(&[]).iter().cloned());
            break;
        }
        if arg == "--game" {
            let Some(name) = args.get(idx + 1) else {
                return Err("--game requires a value".to_owned());
            };
            parsed.explicit_game = Some(name.clone());
            idx += 2;
            continue;
        }
        if let Some(name) = arg.strip_prefix("--game=") {
            if name.is_empty() {
                return Err("--game requires a non-empty value".to_owned());
            }
            parsed.explicit_game = Some(name.to_owned());
            idx += 1;
            continue;
        }
        if arg == "--env" {
            let Some(pair) = args.get(idx + 1) else {
                return Err("--env requires KEY=VALUE".to_owned());
            };
            insert_env_pair(&mut parsed.extra_env, pair)?;
            idx += 2;
            continue;
        }
        if let Some(pair) = arg.strip_prefix("--env=") {
            insert_env_pair(&mut parsed.extra_env, pair)?;
            idx += 1;
            continue;
        }
        if let Some(profile) = arg.strip_prefix('+')
            && !profile.is_empty()
        {
            parsed.add_profiles.push(profile.to_owned());
            idx += 1;
            continue;
        }
        if let Some(profile) = arg.strip_prefix('-')
            && !profile.is_empty()
            && !profile.starts_with('-')
        {
            parsed.remove_profiles.push(profile.to_owned());
            idx += 1;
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

    Ok(parsed)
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
                },
                steam_compat: false,
            }
        );
    }
}
