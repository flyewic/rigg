//! `rigg` CLI binary.

#![forbid(unsafe_code)]
#![expect(clippy::print_stdout, reason = "CLI output")]
#![expect(clippy::print_stderr, reason = "CLI diagnostics")]

mod cli;
mod completions;

use std::env;
use std::path::Path;
use std::process::ExitCode;

use rigg_core::{LaunchPlan, PlanRequest, build_launch_plan, validate_config};
use rigg_engine::{
    ConfigPaths, execute_plan, list_active_scopes, load_config, load_file, stop_scope,
};

use crate::cli::{Command, LaunchArgs, USAGE, parse_args};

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
        Command::Completions(shell) => {
            print!("{}", completions::script(shell));
            ExitCode::SUCCESS
        }
        Command::Validate { path } => run_validate(path.as_deref()),
        Command::Profiles => run_profiles(),
        Command::Runners => run_runners(),
        Command::Ps => run_ps(),
        Command::Kill { query } => run_kill(&query),
        Command::Explain(launch) => run_explain(launch),
        Command::Run(launch) => run_launch(launch),
    }
}

fn run_validate(path: Option<&Path>) -> ExitCode {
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

    match validate_config(&config) {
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

    for name in loaded.config.profiles.keys() {
        let is_default = loaded.config.default_profiles.contains(name);
        if is_default {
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

fn run_explain(mut launch: LaunchArgs) -> ExitCode {
    if launch.command.is_empty() {
        launch.command.push("<command>".to_owned());
    }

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

    match execute_plan(&plan) {
        Ok(outcome) => {
            for err in &outcome.post_hook_errors {
                eprintln!("rigg: {err}");
            }
            let code = u8::try_from(outcome.exit_code).unwrap_or(1);
            ExitCode::from(code)
        }
        Err(err) => {
            eprintln!("rigg: {err}");
            ExitCode::FAILURE
        }
    }
}

fn to_plan_request(launch: LaunchArgs) -> PlanRequest {
    let steam_app_id = env::var("SteamAppId")
        .ok()
        .and_then(|val| val.parse::<u64>().ok());

    PlanRequest {
        command: launch.command,
        explicit_game: launch.explicit_game,
        add_profiles: launch.add_profiles,
        remove_profiles: launch.remove_profiles,
        extra_env: launch.extra_env,
        steam_app_id,
        scope_id: Some(std::process::id().to_string()),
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

    if !plan.env.is_empty() {
        println!("env:");
        for (key, value) in &plan.env {
            println!("  {key}={value}");
        }
    }

    if !plan.unset_env.is_empty() {
        println!("unset_env: {}", plan.unset_env.join(", "));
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
    if !arg.is_empty()
        && arg.bytes().all(|b| {
            b.is_ascii_alphanumeric()
                || matches!(b, b'/' | b'.' | b'-' | b'_' | b'=' | b':' | b'+' | b'@')
        })
    {
        return arg.to_owned();
    }
    let escaped = arg.replace('\'', "'\\''");
    format!("'{escaped}'")
}
