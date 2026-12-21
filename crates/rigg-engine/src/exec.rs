//! Process execution, signal forwarding, process-group companion teardown, and hooks.

use std::env;
use std::fs::File;
use std::io::{self, Write as _};
use std::os::unix::process::{CommandExt as _, ExitStatusExt as _};
use std::path::Path;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use rigg_core::{LaunchPlan, PlannedCompanion};
use rustix::process::{Pid, Signal, kill_process_group};
use signal_hook::consts::signal::{SIGINT, SIGTERM};

use crate::EngineError;

/// Result of executing a [`LaunchPlan`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExecutionOutcome {
    /// Exit code returned by the launched process (`128 + signal` on signal termination).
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

struct CompanionState {
    exited: bool,
    running: Vec<RunningCompanion>,
    errors: Vec<String>,
}

/// Executes `plan`, running pre-hooks, spawning the planned command (and any auto-start companions),
/// forwarding `SIGTERM`/`SIGINT`, and always running process-group teardown and post-hooks.
///
/// # Errors
///
/// Returns [`EngineError`] if a pre-hook fails or the target program cannot be spawned.
pub fn execute_plan(plan: &LaunchPlan) -> Result<ExecutionOutcome, EngineError> {
    execute_plan_with_log(plan, None)
}

/// Executes `plan`, optionally teeing stdout/stderr and a launch header to `log_path`.
///
/// # Errors
///
/// Returns [`EngineError`] if a pre-hook fails or the target program cannot be spawned.
pub fn execute_plan_with_log(
    plan: &LaunchPlan,
    log_path: Option<&Path>,
) -> Result<ExecutionOutcome, EngineError> {
    for hook in &plan.pre_hooks {
        run_hook(hook, plan).map_err(|detail| EngineError::PreHookFailed {
            command: hook.clone(),
            detail,
        })?;
    }

    let log_writer = log_path.and_then(|path| open_log_file(path, plan));
    let mut cmd = build_main_command(plan, log_path, log_writer.is_some());

    let mut main_child = match cmd.spawn() {
        Ok(child) => child,
        Err(source) => {
            let post_hook_errors = run_post_hooks(&plan.post_hooks, plan);
            return Err(EngineError::SpawnFailed {
                program: plan.program.clone(),
                source,
                post_hook_errors,
            });
        }
    };

    let tee_threads = spawn_tee_threads(&mut main_child, log_writer.as_ref());

    let state = Arc::new((
        Mutex::new(CompanionState {
            exited: false,
            running: Vec::new(),
            errors: Vec::new(),
        }),
        Condvar::new(),
    ));

    let mut delay_threads = Vec::new();
    for companion in &plan.companions {
        if companion.delay_ms == 0 {
            if let Ok(mut guard) = state.0.lock() {
                spawn_companion_locked(companion, &mut guard);
            }
        } else {
            let comp = companion.clone();
            let state_ref = Arc::clone(&state);
            delay_threads.push(thread::spawn(move || {
                let (lock, cvar) = &*state_ref;
                if let Ok(initial_guard) = lock.lock() {
                    let wait_res = cvar.wait_timeout_while(
                        initial_guard,
                        Duration::from_millis(comp.delay_ms),
                        |st| !st.exited,
                    );
                    if let Ok((mut state_guard, _)) = wait_res
                        && !state_guard.exited
                    {
                        spawn_companion_locked(&comp, &mut state_guard);
                    }
                }
            }));
        }
    }

    let wait_result = wait_with_signal_forwarding(&mut main_child);

    if let Ok(mut guard) = state.0.lock() {
        guard.exited = true;
    }
    state.1.notify_all();

    for handle in delay_threads {
        drop(handle.join());
    }

    let companion_errors = if let Ok(mut guard) = state.0.lock() {
        cleanup_companions(&mut guard.running);
        std::mem::take(&mut guard.errors)
    } else {
        Vec::new()
    };

    // Wait briefly for stdout/stderr tee threads to drain, but never hang indefinitely
    // if a detached grandchild (e.g. wineserver or pressure-vessel) inherited the pipe FDs.
    drain_tee_threads(tee_threads, Duration::from_millis(500));

    let post_hook_errors = run_post_hooks(&plan.post_hooks, plan);

    let status = wait_result.map_err(|source| EngineError::SpawnFailed {
        program: plan.program.clone(),
        source,
        post_hook_errors: post_hook_errors.clone(),
    })?;

    Ok(ExecutionOutcome {
        exit_code: status_to_code(status),
        post_hook_errors,
        companion_errors,
    })
}

#[expect(
    clippy::fn_params_excessive_bools,
    reason = "single flag controls stdio piping for log teeing"
)]
fn build_main_command(plan: &LaunchPlan, log_path: Option<&Path>, pipe_stdio: bool) -> Command {
    let mut cmd = Command::new(&plan.program);
    cmd.args(&plan.args);
    if let Some(dir) = &plan.working_dir {
        cmd.current_dir(dir);
    }
    for key in &plan.unset_env {
        cmd.env_remove(key);
    }
    cmd.envs(&plan.env);
    if let Some(plan_rw) = plan.env.get("PRESSURE_VESSEL_FILESYSTEMS_RW")
        && let Ok(host_rw) = env::var("PRESSURE_VESSEL_FILESYSTEMS_RW")
        && !host_rw.trim().is_empty()
    {
        let mut merged: Vec<&str> = host_rw.split(':').filter(|part| !part.is_empty()).collect();
        for part in plan_rw.split(':').filter(|part| !part.is_empty()) {
            if !merged.contains(&part) {
                merged.push(part);
            }
        }
        cmd.env("PRESSURE_VESSEL_FILESYSTEMS_RW", merged.join(":"));
    }
    if let Some(path) = log_path
        && plan.env.get("PROTON_LOG").is_some_and(|v| v == "1")
        && !plan.env.contains_key("PROTON_LOG_DIR")
        && env::var_os("PROTON_LOG_DIR").is_none()
        && let Some(dir) = path.parent()
    {
        let proton_dir = dir.join("proton");
        drop(std::fs::create_dir_all(&proton_dir));
        cmd.env("PROTON_LOG_DIR", proton_dir);
    }
    if pipe_stdio {
        cmd.stdout(Stdio::piped());
        cmd.stderr(Stdio::piped());
    }
    cmd
}

fn spawn_tee_threads(
    main_child: &mut Child,
    log_writer: Option<&Arc<Mutex<File>>>,
) -> Vec<(thread::JoinHandle<()>, std::sync::mpsc::Receiver<()>)> {
    let mut handles = Vec::new();
    let Some(writer) = log_writer else {
        return handles;
    };
    if let Some(stdout) = main_child.stdout.take() {
        let log_ref = Arc::clone(writer);
        let (tx, rx) = std::sync::mpsc::channel();
        let handle = thread::spawn(move || {
            tee_stream(stdout, io::stdout(), &log_ref);
            let _ = tx.send(()).ok();
        });
        handles.push((handle, rx));
    }
    if let Some(stderr) = main_child.stderr.take() {
        let log_ref = Arc::clone(writer);
        let (tx, rx) = std::sync::mpsc::channel();
        let handle = thread::spawn(move || {
            tee_stream(stderr, io::stderr(), &log_ref);
            let _ = tx.send(()).ok();
        });
        handles.push((handle, rx));
    }
    handles
}

fn drain_tee_threads(
    threads: Vec<(thread::JoinHandle<()>, std::sync::mpsc::Receiver<()>)>,
    timeout: Duration,
) {
    let deadline = Instant::now() + timeout;
    for (handle, rx) in threads {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if rx.recv_timeout(remaining).is_ok() {
            drop(handle.join());
        }
    }
}

fn open_log_file(path: &Path, plan: &LaunchPlan) -> Option<Arc<Mutex<File>>> {
    let mut file = File::create(path).ok()?;
    let header = format!(
        "=== rigg launch ===\ngame: {}\nprofiles: {}\ncommand: {} {}\n===================\n",
        plan.matched_game.as_deref().unwrap_or("(none)"),
        if plan.active_profiles.is_empty() {
            "(none)".to_owned()
        } else {
            plan.active_profiles.join(", ")
        },
        plan.program,
        plan.args.join(" ")
    );
    drop(file.write_all(header.as_bytes()));
    Some(Arc::new(Mutex::new(file)))
}

fn tee_stream<R: io::Read, W: io::Write>(mut reader: R, mut sink: W, log: &Arc<Mutex<File>>) {
    let mut buf = [0_u8; 4096];
    loop {
        match reader.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => {
                let Some(chunk) = buf.get(..n) else {
                    break;
                };
                drop(sink.write_all(chunk));
                drop(sink.flush());
                if let Ok(mut file) = log.lock() {
                    drop(file.write_all(chunk));
                }
            }
        }
    }
}

fn wait_with_signal_forwarding(child: &mut Child) -> io::Result<ExitStatus> {
    let term_flag = Arc::new(AtomicBool::new(false));
    let int_flag = Arc::new(AtomicBool::new(false));
    let term_id = signal_hook::flag::register(SIGTERM, Arc::clone(&term_flag)).ok();
    let int_id = signal_hook::flag::register(SIGINT, Arc::clone(&int_flag)).ok();

    let mut forwarded = false;
    let result = loop {
        if let Some(status) = child.try_wait()? {
            break Ok(status);
        }
        if !forwarded && (term_flag.load(Ordering::Relaxed) || int_flag.load(Ordering::Relaxed)) {
            let sig = if term_flag.load(Ordering::Relaxed) {
                Signal::TERM
            } else {
                Signal::INT
            };
            if let Ok(raw_pid) = i32::try_from(child.id())
                && let Some(pid) = Pid::from_raw(raw_pid)
            {
                let _ignored = rustix::process::kill_process(pid, sig);
            }
            forwarded = true;
        }
        thread::sleep(Duration::from_millis(25));
    };

    if let Some(id) = term_id {
        signal_hook::low_level::unregister(id);
    }
    if let Some(id) = int_id {
        signal_hook::low_level::unregister(id);
    }
    result
}

fn spawn_companion_locked(companion: &PlannedCompanion, state: &mut CompanionState) {
    let mut cmd = Command::new(&companion.program);
    cmd.args(&companion.args);
    if let Some(dir) = &companion.working_dir {
        cmd.current_dir(dir);
    }
    for key in &companion.unset_env {
        cmd.env_remove(key);
    }
    cmd.envs(&companion.env);
    if companion.kill_on_exit {
        cmd.process_group(0);
    }

    match cmd.spawn() {
        Ok(child) => state.running.push(RunningCompanion {
            child,
            kill_on_exit: companion.kill_on_exit,
        }),
        Err(err) => state.errors.push(format!(
            "companion `{}` (`{}`) failed to spawn: {err}",
            companion.name, companion.program
        )),
    }
}

fn cleanup_companions(running: &mut [RunningCompanion]) {
    // Phase 1: send SIGTERM to each kill_on_exit companion's entire process group.
    for item in &mut *running {
        if !item.kill_on_exit {
            continue;
        }
        if let Ok(raw_pid) = i32::try_from(item.child.id())
            && let Some(pgid) = Pid::from_raw(raw_pid)
        {
            let _ignored = kill_process_group(pgid, Signal::TERM);
        }
    }

    // Phase 2: allow brief graceful shutdown, then escalate to SIGKILL on the process group.
    let deadline = Instant::now() + Duration::from_millis(1500);
    for item in &mut *running {
        if !item.kill_on_exit {
            continue;
        }
        loop {
            if matches!(item.child.try_wait(), Ok(Some(_)) | Err(_)) {
                break;
            }
            if Instant::now() >= deadline {
                if let Ok(raw_pid) = i32::try_from(item.child.id())
                    && let Some(pgid) = Pid::from_raw(raw_pid)
                {
                    let _ignored = kill_process_group(pgid, Signal::KILL);
                }
                drop(item.child.kill());
                drop(item.child.wait());
                break;
            }
            thread::sleep(Duration::from_millis(20));
        }
    }
}

fn run_hook(command: &str, plan: &LaunchPlan) -> Result<(), String> {
    let mut cmd = Command::new("sh");
    cmd.arg("-c").arg(command);
    if let Some(dir) = &plan.working_dir
        && Path::new(dir).is_dir()
    {
        cmd.current_dir(dir);
    }
    for key in &plan.unset_env {
        cmd.env_remove(key);
    }
    cmd.envs(&plan.env);

    let status = cmd
        .status()
        .map_err(|err| format!("failed to spawn shell: {err}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("exited with code {}", status_to_code(status)))
    }
}

fn run_post_hooks(hooks: &[String], plan: &LaunchPlan) -> Vec<String> {
    let mut errors = Vec::new();
    for hook in hooks {
        if let Err(detail) = run_hook(hook, plan) {
            errors.push(format!("post-hook `{hook}` failed: {detail}"));
        }
    }
    errors
}

pub(crate) fn status_to_code(status: ExitStatus) -> i32 {
    if let Some(code) = status.code() {
        return code;
    }
    if let Some(sig) = status.signal() {
        return 128 + sig;
    }
    1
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
            "--no-pager",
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
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_owned();
        let detail = if stderr.is_empty() {
            format!("exited with code {}", status_to_code(output.status))
        } else {
            stderr
        };
        return Err(EngineError::SystemctlFailed(detail));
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
/// Returns [`EngineError::SystemctlFailed`] if `query` is empty, no unique active scope matches,
/// or `systemctl stop` fails.
pub fn stop_scope(query: &str) -> Result<String, EngineError> {
    if query.trim().is_empty() {
        return Err(EngineError::SystemctlFailed(
            "scope query must not be empty".to_owned(),
        ));
    }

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

    let output = Command::new("systemctl")
        .args(["--user", "--no-pager", "stop", &unit])
        .output()
        .map_err(|err| EngineError::SystemctlFailed(err.to_string()))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_owned();
        let detail = if stderr.is_empty() {
            format!(
                "`systemctl --user stop {unit}` exited with code {}",
                status_to_code(output.status)
            )
        } else {
            stderr
        };
        return Err(EngineError::SystemctlFailed(detail));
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
        let shell = env::var("SHELL")
            .ok()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "/bin/sh".to_owned());
        (shell, Vec::new())
    };

    let mut cmd = Command::new(&program);
    cmd.args(&args);
    if let Some(dir) = &plan.working_dir {
        cmd.current_dir(dir);
    }
    for key in &plan.unset_env {
        cmd.env_remove(key);
    }
    cmd.envs(&plan.env);
    if let Some(game) = &plan.matched_game {
        cmd.env("RIGG_SHELL_GAME", game);
    }

    let status = cmd.status().map_err(|source| EngineError::SpawnFailed {
        program,
        source,
        post_hook_errors: Vec::new(),
    })?;
    Ok(status_to_code(status))
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    #[test]
    fn executes_command_and_runs_post_hooks_with_plan_env_on_failure() {
        let dir = tempfile::tempdir().unwrap();
        let marker = dir.path().join("ran");
        let plan = LaunchPlan {
            program: "sh".into(),
            args: vec!["-c".into(), "exit 7".into()],
            working_dir: None,
            env: BTreeMap::from([("HOOK_VAL".into(), "from-plan".into())]),
            unset_env: Vec::new(),
            pre_hooks: Vec::new(),
            post_hooks: vec![format!("echo \"$HOOK_VAL\" > '{}'", marker.display())],
            deps: Vec::new(),
            companions: Vec::new(),
            save_mounts: Vec::new(),
            save_backup: false,
            ludusavi_name: None,
            matched_game: None,
            scope_label: "sh".into(),
            active_profiles: Vec::new(),
            provenance: Vec::new(),
        };

        let outcome = execute_plan(&plan).unwrap();
        assert_eq!(outcome.exit_code, 7);
        assert_eq!(outcome.post_hook_errors, Vec::<String>::new());
        assert_eq!(
            std::fs::read_to_string(&marker).unwrap().trim(),
            "from-plan"
        );
    }

    #[test]
    fn stop_scope_rejects_empty_query() {
        assert!(stop_scope("").is_err());
        assert!(stop_scope("   ").is_err());
    }
}
