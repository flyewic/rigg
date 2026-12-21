//! Process execution, environment application, and guaranteed post-hook teardown.

use std::process::{Child, Command, ExitStatus};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use rigg_core::{LaunchPlan, PlannedCompanion};

use crate::EngineError;

/// Result of executing a [`LaunchPlan`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExecutionOutcome {
    /// Exit code returned by the launched process (128 + signal or 1 on unknown).
    pub exit_code: i32,
    /// Non-fatal errors reported by post-exit hooks.
    pub post_hook_errors: Vec<String>,
    /// Non-fatal errors reported while spawning companion processes.
    pub companion_errors: Vec<String>,
}

struct RunningCompanion {
    child: Child,
    kill_on_exit: bool,
}

/// Executes `plan`, running pre-hooks, spawning the planned command (and any auto-start companions),
/// and always running teardown and post-hooks.
///
/// # Errors
///
/// Returns [`EngineError`] if a pre-hook fails or the target program cannot be spawned.
pub fn execute_plan(plan: &LaunchPlan) -> Result<ExecutionOutcome, EngineError> {
    for hook in &plan.pre_hooks {
        run_hook(hook).map_err(|detail| EngineError::PreHookFailed {
            command: hook.clone(),
            detail,
        })?;
    }

    let mut cmd = Command::new(&plan.program);
    cmd.args(&plan.args);
    if let Some(dir) = &plan.working_dir
        && std::path::Path::new(dir).is_dir()
    {
        cmd.current_dir(dir);
    }
    for key in &plan.unset_env {
        cmd.env_remove(key);
    }
    cmd.envs(&plan.env);

    let spawn_result = cmd.spawn();
    let mut main_child = match spawn_result {
        Ok(child) => child,
        Err(source) => {
            let _post_errors = run_post_hooks(&plan.post_hooks);
            return Err(EngineError::SpawnFailed {
                program: plan.program.clone(),
                source,
            });
        }
    };

    let game_exited = Arc::new(AtomicBool::new(false));
    let running: Arc<Mutex<Vec<RunningCompanion>>> = Arc::new(Mutex::new(Vec::new()));
    let errors: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let mut delay_threads = Vec::new();

    for companion in &plan.companions {
        if companion.delay_ms == 0 {
            spawn_companion_into(companion, &running, &errors);
        } else {
            let comp = companion.clone();
            let exited = Arc::clone(&game_exited);
            let running_ref = Arc::clone(&running);
            let errors_ref = Arc::clone(&errors);
            delay_threads.push(thread::spawn(move || {
                if wait_delay_or_exit(comp.delay_ms, &exited) {
                    spawn_companion_into(&comp, &running_ref, &errors_ref);
                }
            }));
        }
    }

    let wait_result = main_child.wait();
    game_exited.store(true, Ordering::SeqCst);

    for handle in delay_threads {
        drop(handle.join());
    }

    cleanup_companions(&running);
    let post_hook_errors = run_post_hooks(&plan.post_hooks);
    let companion_errors = errors.lock().map_or_default(|guard| guard.clone());

    let status = wait_result.map_err(|source| EngineError::SpawnFailed {
        program: plan.program.clone(),
        source,
    })?;

    Ok(ExecutionOutcome {
        exit_code: status_to_code(status),
        post_hook_errors,
        companion_errors,
    })
}

fn wait_delay_or_exit(delay_ms: u64, game_exited: &AtomicBool) -> bool {
    let mut remaining = delay_ms;
    while remaining > 0 {
        if game_exited.load(Ordering::SeqCst) {
            return false;
        }
        let step = remaining.min(100);
        thread::sleep(Duration::from_millis(step));
        remaining -= step;
    }
    !game_exited.load(Ordering::SeqCst)
}

fn spawn_companion_into(
    companion: &PlannedCompanion,
    running: &Arc<Mutex<Vec<RunningCompanion>>>,
    errors: &Arc<Mutex<Vec<String>>>,
) {
    let mut cmd = Command::new(&companion.program);
    cmd.args(&companion.args);
    if let Some(dir) = &companion.working_dir
        && std::path::Path::new(dir).is_dir()
    {
        cmd.current_dir(dir);
    }
    for key in &companion.unset_env {
        cmd.env_remove(key);
    }
    cmd.envs(&companion.env);

    match cmd.spawn() {
        Ok(child) => {
            if let Ok(mut guard) = running.lock() {
                guard.push(RunningCompanion {
                    child,
                    kill_on_exit: companion.kill_on_exit,
                });
            }
        }
        Err(err) => {
            if let Ok(mut guard) = errors.lock() {
                guard.push(format!(
                    "companion `{}` (`{}`) failed to spawn: {err}",
                    companion.name, companion.program
                ));
            }
        }
    }
}

fn cleanup_companions(running: &Arc<Mutex<Vec<RunningCompanion>>>) {
    if let Ok(mut guard) = running.lock() {
        for item in guard.iter_mut() {
            if item.kill_on_exit {
                drop(item.child.kill());
                drop(item.child.wait());
            }
        }
    }
}

fn run_hook(command: &str) -> Result<(), String> {
    let status = Command::new("sh")
        .arg("-c")
        .arg(command)
        .status()
        .map_err(|err| format!("failed to spawn shell: {err}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("exited with code {}", status_to_code(status)))
    }
}

fn run_post_hooks(hooks: &[String]) -> Vec<String> {
    let mut errors = Vec::new();
    for hook in hooks {
        if let Err(detail) = run_hook(hook) {
            errors.push(format!("post-hook `{hook}` failed: {detail}"));
        }
    }
    errors
}

fn status_to_code(status: ExitStatus) -> i32 {
    status.code().unwrap_or(1)
}

/// Lists active `rigg-*.scope` units in the user's systemd instance.
///
/// # Errors
///
/// Returns [`EngineError::SystemctlFailed`] if `systemctl` cannot be executed.
pub fn list_active_scopes() -> Result<Vec<String>, EngineError> {
    let output = Command::new("systemctl")
        .args([
            "--user",
            "list-units",
            "--type=scope",
            "--state=active",
            "--no-legend",
            "--plain",
            "rigg-*.scope",
        ])
        .output()
        .map_err(|err| EngineError::SystemctlFailed(err.to_string()))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(EngineError::SystemctlFailed(stderr.trim().to_owned()));
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    let units = stdout
        .lines()
        .filter_map(|line| line.split_whitespace().next())
        .map(ToOwned::to_owned)
        .collect();
    Ok(units)
}

/// Stops an active `rigg-*.scope` unit by exact name or substring match.
///
/// # Errors
///
/// Returns [`EngineError::SystemctlFailed`] if no unique active scope matches or `systemctl stop` fails.
pub fn stop_scope(query: &str) -> Result<String, EngineError> {
    let active = list_active_scopes()?;
    let matches: Vec<String> = if active.iter().any(|u| u == query) {
        vec![query.to_owned()]
    } else {
        active.into_iter().filter(|u| u.contains(query)).collect()
    };

    let unit = match matches.as_slice() {
        [] => {
            return Err(EngineError::SystemctlFailed(format!(
                "no active rigg scope matching `{query}`"
            )));
        }
        [only] => only.clone(),
        many => {
            return Err(EngineError::SystemctlFailed(format!(
                "ambiguous scope `{query}`; matches: {}",
                many.join(", ")
            )));
        }
    };

    let status = Command::new("systemctl")
        .args(["--user", "stop", &unit])
        .status()
        .map_err(|err| EngineError::SystemctlFailed(err.to_string()))?;

    if !status.success() {
        return Err(EngineError::SystemctlFailed(format!(
            "`systemctl --user stop {unit}` exited with code {}",
            status_to_code(status)
        )));
    }

    Ok(unit)
}

/// Spawns an interactive shell (or one-off command) configured with `plan`'s environment.
///
/// # Errors
///
/// Returns [`EngineError::SpawnFailed`] if the shell or command cannot be spawned.
pub fn spawn_shell(plan: &LaunchPlan, command: &[String]) -> Result<i32, EngineError> {
    let (program, args): (String, Vec<String>) = if let Some((first, rest)) = command.split_first()
    {
        (first.clone(), rest.to_vec())
    } else {
        let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/sh".to_owned());
        (shell, Vec::new())
    };

    let mut cmd = Command::new(&program);
    cmd.args(&args);
    if let Some(dir) = &plan.working_dir
        && std::path::Path::new(dir).is_dir()
    {
        cmd.current_dir(dir);
    }
    for key in &plan.unset_env {
        cmd.env_remove(key);
    }
    cmd.envs(&plan.env);
    if let Some(game) = &plan.matched_game {
        cmd.env("RIGG_SHELL_GAME", game);
    }

    let status = cmd
        .status()
        .map_err(|source| EngineError::SpawnFailed { program, source })?;
    Ok(status_to_code(status))
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    #[test]
    fn executes_command_and_runs_post_hooks_on_failure() {
        let dir = tempfile::tempdir().unwrap();
        let marker = dir.path().join("ran");
        let plan = LaunchPlan {
            program: "sh".into(),
            args: vec!["-c".into(), "exit 7".into()],
            working_dir: None,
            env: BTreeMap::new(),
            unset_env: Vec::new(),
            pre_hooks: Vec::new(),
            post_hooks: vec![format!("touch '{}'", marker.display())],
            deps: Vec::new(),
            companions: Vec::new(),
            matched_game: None,
            active_profiles: Vec::new(),
            provenance: Vec::new(),
        };

        let outcome = execute_plan(&plan).unwrap();
        assert_eq!(outcome.exit_code, 7);
        assert_eq!(outcome.post_hook_errors, Vec::<String>::new());
        assert!(marker.exists());
    }
}
