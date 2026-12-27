//! PTY-backed process task support.
//!
//! Process tasks run commands inside a pseudo terminal so interactive terminal
//! output, ANSI control sequences, and resize events behave like a real shell.

use crate::common::wait_for_completion;
use crate::constants::{
    DEFAULT_TASK_STEP_TOTAL, DEVICE_STATUS_REPORT_REQUEST, DEVICE_STATUS_REPORT_RESPONSE,
    DEVICE_STATUS_REPORT_TAIL_BYTES, PROCESS_FINISH_SETTLE_MS, PROCESS_READ_BUFFER_BYTES,
    PROCESS_WAIT_POLL_MS, PTY_PIXEL_HEIGHT, PTY_PIXEL_WIDTH, STATUS_FAILED, STATUS_SUCCESS,
};
use crate::types::{
    RendererEvent, TaskCommandSpec, TaskCompletion, TaskHandle, TaskSpec, TermState,
};
use portable_pty::{Child, CommandBuilder, PtySize, native_pty_system};
use std::sync::mpsc::Receiver;
use std::{
    fs,
    path::Path,
    process::{Command as StdCommand, Stdio},
    sync::{Arc, Mutex, atomic::Ordering, mpsc::Sender},
    thread,
    time::Duration,
};

/// Drop AppRun's Python paths and bundled libraries only for host tools.
/// Keep the GUI's own environment (including WebKit helpers) unchanged.
pub fn configure_host_command(command: &mut StdCommand) {
    for (key, value) in appimage_overrides() {
        match value {
            Some(value) => {
                command.env(key, value);
            }
            None => {
                command.env_remove(key);
            }
        }
    }
}

/// Only linuxdeploy's AppRun injects these paths. Never change the parent
/// environment: the GTK and WebKit processes still need the bundled libraries.
pub fn appimage_root() -> Option<std::path::PathBuf> {
    if !cfg!(target_os = "linux") {
        return None;
    }
    let root = std::path::PathBuf::from(std::env::var_os("APPDIR")?);
    (root.is_absolute() && root.parent().is_some()).then_some(root)
}

fn appimage_overrides() -> Vec<(&'static str, Option<std::ffi::OsString>)> {
    let Some(root) = appimage_root() else {
        return Vec::new();
    };
    let mut changes = Vec::new();
    if std::env::var_os("PYTHONHOME").is_some_and(|home| Path::new(&home).starts_with(&root)) {
        changes.push(("PYTHONHOME", None));
    }
    for key in ["PYTHONPATH", "LD_LIBRARY_PATH"] {
        if let Some(value) = std::env::var_os(key) {
            changes.push((key, without_appdir(&root, &value)));
        }
    }
    changes
}

fn without_appdir(root: &Path, value: &std::ffi::OsStr) -> Option<std::ffi::OsString> {
    // AppRun also appends an empty component when the original variable was
    // unset. Do not leave the current working directory in the loader search.
    let paths = std::env::split_paths(value)
        .filter(|p| !p.as_os_str().is_empty() && !p.starts_with(root));
    std::env::join_paths(paths).ok().filter(|s| !s.is_empty())
}

/// Command configuration for a process task.
#[derive(Clone)]
pub struct ScriptCommand {
    /// Program executable to spawn.
    pub program: String,
    /// Arguments passed to the executable.
    pub args: Vec<String>,
    /// Human-readable command displayed in task metadata.
    pub display: String,
    /// Script Run Directory
    pub cwd: String,
    /// Script Run Env Var
    pub env: Vec<(String, String)>,
    /// Whether the process should be spawned and detached instead of waited on.
    pub detached: bool,
    /// Optional pid file written when a detached process starts.
    pub detached_pid_file: Option<String>,
}

impl From<ScriptCommand> for TaskCommandSpec {
    /// Handles the from workflow.
    fn from(script: ScriptCommand) -> Self {
        Self {
            command: script.display,
            program: script.program,
            args: script.args,
            cwd: script.cwd,
            env: script.env,
            detached: script.detached,
            detached_pid_file: script.detached_pid_file,
        }
    }
}

/// Builds a [`TaskSpec`] for a PTY-backed process task.
///
pub fn create_process_task(
    task_id: &str,
    region_id: &str,
    step_index: u8,
    name: &str,
    script: ScriptCommand,
) -> TaskSpec {
    create_process_task_with_total(
        task_id,
        region_id,
        step_index,
        DEFAULT_TASK_STEP_TOTAL,
        name,
        script,
    )
}

/// Builds a [`TaskSpec`] for a PTY-backed process task with an explicit total.
pub fn create_process_task_with_total(
    task_id: &str,
    region_id: &str,
    step_index: u8,
    step_total: u8,
    name: &str,
    script: ScriptCommand,
) -> TaskSpec {
    TaskSpec {
        task_id: task_id.to_string(),
        region_id: region_id.to_string(),
        step_index,
        step_total,
        name: name.to_string(),
        command: script.display,
        program: script.program,
        args: script.args,
        cwd: script.cwd,
        env: script.env,
        detached: script.detached,
        detached_pid_file: script.detached_pid_file,
        after: Vec::new(),
        running_region_max_lines: None,
        running_region_unlimited: false,
    }
}

/// Handles the contains device status report workflow.
fn contains_device_status_report(tail: &mut Vec<u8>, bytes: &[u8]) -> bool {
    tail.extend_from_slice(bytes);
    let found = tail
        .windows(DEVICE_STATUS_REPORT_REQUEST.len())
        .any(|window| window == DEVICE_STATUS_REPORT_REQUEST);
    let keep_from = tail.len().saturating_sub(DEVICE_STATUS_REPORT_TAIL_BYTES);
    tail.drain(..keep_from);
    found
}

/// Spawns a process task and streams its output to the renderer.
///
/// The task is rejected when `session_id` is stale. On success, task metadata is
/// inserted into [`TermState`], a start event is emitted, and background threads
/// forward output and final completion status.
pub fn spawn_process_task(
    inner: &Arc<Mutex<TermState>>,
    session_id: &str,
    spec: TaskSpec,
    renderer_tx: &Sender<RendererEvent>,
    completion_tx: &Sender<TaskCompletion>,
) -> Result<(), String> {
    {
        let state = inner.lock().map_err(|_| "term manager lock poisoned")?;
        if state.current_session_id.as_deref() != Some(session_id) {
            return Err("stale term session".to_string());
        }
    }

    renderer_tx
        .send(RendererEvent::TaskStarted(spec.clone()))
        .map_err(|error| error.to_string())?;

    let wait_tx = renderer_tx.clone();
    let wait_completion_tx = completion_tx.clone();
    let wait_inner = Arc::clone(inner);
    let wait_task_id = spec.task_id.clone();
    let wait_region_id = spec.region_id.clone();
    let wait_session_id = session_id.to_string();
    let commands = spec.process_commands();
    thread::spawn(move || {
        let mut status = STATUS_SUCCESS.to_string();
        let mut exit_code = Some(0);
        let mut error = None;

        for command in commands {
            match run_one_process_command(
                &wait_inner,
                &wait_session_id,
                &wait_task_id,
                &wait_region_id,
                &wait_task_id,
                command,
                &wait_tx,
            ) {
                Ok(code) if code == 0 => {
                    exit_code = Some(code);
                }
                Ok(code) => {
                    status = STATUS_FAILED.to_string();
                    exit_code = Some(code);
                    break;
                }
                Err(command_error) => {
                    status = STATUS_FAILED.to_string();
                    exit_code = None;
                    error = Some(command_error);
                    break;
                }
            }
        }

        if let Ok(mut state) = wait_inner.lock()
            && state.current_session_id.as_deref() == Some(wait_session_id.as_str())
        {
            state.tasks.remove(&wait_task_id);
        }
        let success = status == STATUS_SUCCESS;
        let _ = wait_tx.send(RendererEvent::TaskFinished {
            task_id: wait_task_id.clone(),
            region_id: wait_region_id,
            status,
            exit_code,
            error,
        });
        let _ = wait_completion_tx.send(TaskCompletion {
            task_id: wait_task_id,
            success,
        });
    });

    Ok(())
}

/// Performs the run one process command operation.
fn run_one_process_command(
    inner: &Arc<Mutex<TermState>>,
    session_id: &str,
    task_id: &str,
    region_id: &str,
    handle_id: &str,
    command_spec: TaskCommandSpec,
    renderer_tx: &Sender<RendererEvent>,
) -> Result<i32, String> {
    let (rows, cols) = {
        let state = inner.lock().map_err(|_| "term manager lock poisoned")?;
        if state.current_session_id.as_deref() != Some(session_id) {
            return Err("stale term session".to_string());
        }
        (state.rows, state.cols)
    };

    if command_spec.detached {
        return spawn_detached_process_command(task_id, region_id, command_spec, renderer_tx);
    }

    let pty_system = native_pty_system();
    let pair = pty_system
        .openpty(PtySize {
            rows,
            cols,
            pixel_width: PTY_PIXEL_WIDTH,
            pixel_height: PTY_PIXEL_HEIGHT,
        })
        .map_err(|error| error.to_string())?;
    let mut reader = pair
        .master
        .try_clone_reader()
        .map_err(|error| error.to_string())?;
    let writer = pair
        .master
        .take_writer()
        .map_err(|error| error.to_string())?;

    let mut command = CommandBuilder::new(&command_spec.program);
    // The PTY builder captures its own environment instead of using StdCommand.
    for (key, value) in appimage_overrides() {
        match value {
            Some(value) => {
                command.env(key, value);
            }
            None => {
                command.env_remove(key);
            }
        }
    }
    command.cwd(&command_spec.cwd);
    for (key, value) in &command_spec.env {
        command.env(key.as_str(), value.as_str());
    }
    command.args(command_spec.args);
    let child = pair
        .slave
        .spawn_command(command)
        .map_err(|error| error.to_string())?;
    let child: Box<dyn Child + Send> = child;
    drop(pair.slave);

    let child = Arc::new(Mutex::new(child));
    let writer = Arc::new(Mutex::new(writer));
    let handle = Arc::new(TaskHandle::Process {
        child: Arc::clone(&child),
        master: Some(Arc::new(Mutex::new(pair.master))),
    });

    {
        let mut state = inner.lock().map_err(|_| "term manager lock poisoned")?;
        let parent_cancelled = state.tasks.get(task_id).is_some_and(|handle| {
            matches!(handle.as_ref(), TaskHandle::Thread { cancel } if cancel.load(Ordering::Relaxed))
        });
        if state.current_session_id.as_deref() != Some(session_id) || parent_cancelled {
            drop(state);
            if let Ok(mut child) = child.lock() {
                let _ = child.kill();
                let _ = child.wait();
            }
            return Err("stale term session".to_string());
        }
        state
            .tasks
            .insert(handle_id.to_string(), Arc::clone(&handle));
    }

    let read_tx = renderer_tx.clone();
    let read_task_id = task_id.to_string();
    let read_region_id = region_id.to_string();
    let read_writer = Arc::clone(&writer);
    thread::spawn(move || {
        let mut buffer = [0_u8; PROCESS_READ_BUFFER_BYTES];
        let mut control_tail = Vec::new();
        loop {
            match reader.read(&mut buffer) {
                Ok(0) => break,
                Ok(size) => {
                    if contains_device_status_report(&mut control_tail, &buffer[..size])
                        && let Ok(mut writer) = read_writer.lock()
                    {
                        let _ = writer.write_all(DEVICE_STATUS_REPORT_RESPONSE);
                        let _ = writer.flush();
                    }
                    let _ = read_tx.send(RendererEvent::Output {
                        task_id: read_task_id.clone(),
                        region_id: read_region_id.clone(),
                        chunk: buffer[..size].to_vec(),
                    });
                }
                Err(_) => break,
            }
        }
    });

    let exit_code = loop {
        let wait_result = {
            match child.lock() {
                Ok(mut child) => child.try_wait(),
                Err(_) => return Err("term child lock poisoned".to_string()),
            }
        };

        match wait_result {
            Ok(Some(exit_status)) => break exit_status.exit_code() as i32,
            Ok(None) => thread::sleep(Duration::from_millis(PROCESS_WAIT_POLL_MS)),
            Err(error) => return Err(error.to_string()),
        }
    };

    thread::sleep(Duration::from_millis(PROCESS_FINISH_SETTLE_MS));

    if let Ok(mut state) = inner.lock()
        && state.current_session_id.as_deref() == Some(session_id)
        && state
            .tasks
            .get(handle_id)
            .is_some_and(|current| Arc::ptr_eq(current, &handle))
    {
        state.tasks.remove(handle_id);
    }

    Ok(exit_code)
}

/// Performs the spawn detached process command operation.
fn spawn_detached_process_command(
    task_id: &str,
    region_id: &str,
    command_spec: TaskCommandSpec,
    renderer_tx: &Sender<RendererEvent>,
) -> Result<i32, String> {
    let mut command = StdCommand::new(&command_spec.program);
    configure_host_command(&mut command);
    command
        .args(&command_spec.args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if !command_spec.cwd.is_empty() {
        command.current_dir(&command_spec.cwd);
    }
    for (key, value) in &command_spec.env {
        command.env(key, value);
    }
    hide_process_window(&mut command);

    let mut child = command.spawn().map_err(|error| error.to_string())?;
    let pid = child.id();
    if let Some(pid_file) = &command_spec.detached_pid_file {
        write_pid_file(Path::new(pid_file), pid)?;
    }

    capture_detached_process_output(&mut child, task_id, region_id, Some(renderer_tx));

    thread::spawn(move || {
        let _ = child.wait();
    });

    let _ = renderer_tx.send(RendererEvent::Output {
        task_id: task_id.to_string(),
        region_id: region_id.to_string(),
        chunk: format!("Detached process started with pid {pid}\r\n").into_bytes(),
    });

    Ok(0)
}

/// Keep draining both pipes after Setup hands off to the main window.
pub fn capture_detached_process_output(
    child: &mut std::process::Child,
    task_id: &str,
    region_id: &str,
    renderer_tx: Option<&Sender<RendererEvent>>,
) {
    if let Some(stdout) = child.stdout.take() {
        spawn_output_reader(
            stdout,
            task_id.to_string(),
            region_id.to_string(),
            renderer_tx.cloned(),
            0,
        );
    }
    if let Some(stderr) = child.stderr.take() {
        spawn_output_reader(
            stderr,
            task_id.to_string(),
            region_id.to_string(),
            renderer_tx.cloned(),
            0,
        );
    }
}

/// Streams output and optionally retains a bounded tail for error reporting.
fn spawn_output_reader<R>(
    mut reader: R,
    task_id: String,
    region_id: String,
    renderer_tx: Option<Sender<RendererEvent>>,
    tail_limit: usize,
) -> thread::JoinHandle<Vec<u8>>
where
    R: std::io::Read + Send + 'static,
{
    thread::spawn(move || {
        let mut buffer = [0_u8; PROCESS_READ_BUFFER_BYTES];
        let mut tail = Vec::new();
        #[cfg(feature = "desktop")]
        let mut background = crate::renderer::OutputLog::default();
        loop {
            match reader.read(&mut buffer) {
                Ok(0) => break,
                Ok(size) => {
                    let chunk = &buffer[..size];
                    if tail_limit > 0 {
                        tail.extend_from_slice(chunk);
                        let discard = tail.len().saturating_sub(tail_limit);
                        tail.drain(..discard);
                    }
                    let event = RendererEvent::Output {
                        task_id: task_id.clone(),
                        region_id: region_id.clone(),
                        chunk: chunk.to_vec(),
                    };
                    let unsent = match &renderer_tx {
                        Some(tx) => match tx.send(event) {
                            Ok(()) => continue,
                            Err(error) => error.0,
                        },
                        None => event,
                    };
                    #[cfg(feature = "desktop")]
                    background.record(&unsent);
                    #[cfg(not(feature = "desktop"))]
                    drop(unsent);
                }
                Err(_) => break,
            }
        }
        tail
    })
}

/// Performs the write pid file operation.
fn write_pid_file(path: &Path, pid: u32) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    fs::write(path, pid.to_string()).map_err(|error| error.to_string())
}

/// Handles the hide process window workflow.
#[cfg(windows)]
fn hide_process_window(command: &mut StdCommand) {
    use std::os::windows::process::CommandExt;
    command.creation_flags(0x08000000);
}

/// Handles the hide process window workflow.
#[cfg(not(windows))]
fn hide_process_window(_command: &mut StdCommand) {}

/// Runs a command with pipes and no terminal input, while retaining the
/// session's process handle for cancellation. Returns Git-style stderr
/// diagnostics to the caller as well as streaming both pipes to the renderer.
pub fn run_piped_command(
    inner: &Arc<Mutex<TermState>>,
    session_id: &str,
    task_id: &str,
    region_id: &str,
    script: ScriptCommand,
    renderer_tx: &Sender<RendererEvent>,
) -> Result<(), String> {
    let (code, diagnostics) = run_piped_command_status(
        inner, session_id, task_id, region_id, script, renderer_tx,
    )?;
    let detail = String::from_utf8_lossy(&diagnostics);
    if code == 0 {
        Ok(())
    } else if detail.trim().is_empty() {
        Err(format!("process exited with code {code}"))
    } else {
        Err(format!("process exited with code {code}: {}", detail.trim()))
    }
}

/// Stream both pipes and return the exit code and bounded stderr tail separately.
/// This lets callers classify failures without parsing a formatted error message.
pub fn run_piped_command_status(
    inner: &Arc<Mutex<TermState>>,
    session_id: &str,
    task_id: &str,
    region_id: &str,
    script: ScriptCommand,
    renderer_tx: &Sender<RendererEvent>,
) -> Result<(u32, Vec<u8>), String> {
    let mut command = StdCommand::new(&script.program);
    configure_host_command(&mut command);
    command
        .args(&script.args)
        .current_dir(&script.cwd)
        .envs(script.env)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    hide_process_window(&mut command);
    let handle_id = format!("{task_id}:piped:{}", uuid::Uuid::new_v4());
    let (child, stdout, stderr) = {
        let mut state = inner.lock().map_err(|_| "term manager lock poisoned")?;
        let cancelled = state.tasks.get(task_id).is_some_and(|handle| {
            matches!(handle.as_ref(), TaskHandle::Thread { cancel } if cancel.load(Ordering::Relaxed))
        });
        if state.current_session_id.as_deref() != Some(session_id) || cancelled {
            return Err("stale or cancelled term session".into());
        }
        let mut child = command.spawn().map_err(|error| error.to_string())?;
        let stdout = child.stdout.take().expect("piped stdout");
        let stderr = child.stderr.take().expect("piped stderr");
        let child: Arc<Mutex<Box<dyn Child + Send>>> = Arc::new(Mutex::new(Box::new(child)));
        state.tasks.insert(
            handle_id.clone(),
            Arc::new(TaskHandle::Process {
                child: Arc::clone(&child),
                master: None,
            }),
        );
        (child, stdout, stderr)
    };
    spawn_output_reader(stdout, task_id.into(), region_id.into(), Some(renderer_tx.clone()), 0);
    let diagnostics = spawn_output_reader(
        stderr,
        task_id.into(),
        region_id.into(),
        Some(renderer_tx.clone()),
        16 * 1024,
    );
    let exit = loop {
        let status = child
            .lock()
            .map_err(|_| "term child lock poisoned")?
            .try_wait();
        match status {
            Ok(None) => thread::sleep(Duration::from_millis(PROCESS_WAIT_POLL_MS)),
            status => break status,
        }
    };
    {
        let mut state = inner.lock().map_err(|_| "term manager lock poisoned")?;
        if state.current_session_id.as_deref() != Some(session_id) {
            return Err("stale term session".into());
        }
        state.tasks.remove(&handle_id);
    }
    let code = exit.map_err(|error| error.to_string())?.expect("child exited").exit_code();
    let diagnostics = diagnostics.join().map_err(|_| "could not read child stderr")?;
    Ok((code, diagnostics))
}

/// Spawns a process task and blocks until that specific task completes.
///
/// Returns `false` when spawning fails, the completion channel closes, or the
/// process exits unsuccessfully.
pub fn run_process_and_wait(
    inner: &Arc<Mutex<TermState>>,
    session_id: &str,
    spec: TaskSpec,
    renderer_tx: &Sender<RendererEvent>,
    completion_tx: &Sender<TaskCompletion>,
    completion_rx: &Receiver<TaskCompletion>,
) -> bool {
    let task_id = spec.task_id.clone();
    if spawn_process_task(inner, session_id, spec, renderer_tx, completion_tx).is_err() {
        return false;
    }
    wait_for_completion(completion_rx, &task_id)
        .map(|completion| completion.success)
        .unwrap_or(false)
}

/// Runs a process task synchronously through the existing PTY and chunk renderer.
/// The caller owns the surrounding task lifecycle and completion event.
pub fn run_process_commands(
    inner: &Arc<Mutex<TermState>>,
    session_id: &str,
    spec: TaskSpec,
    renderer_tx: &Sender<RendererEvent>,
) -> Result<(), String> {
    // Keep the enclosing thread registered so abort sets its cancellation flag
    // as well as killing this child, including between sequential commands.
    let handle_id = format!("{}:pty:{}", spec.task_id, uuid::Uuid::new_v4());
    for command in spec.process_commands() {
        {
            let state = inner.lock().map_err(|_| "term manager lock poisoned")?;
            let parent_cancelled = state.tasks.get(&spec.task_id).is_some_and(|handle| {
                matches!(handle.as_ref(), TaskHandle::Thread { cancel } if cancel.load(Ordering::Relaxed))
            });
            if state.current_session_id.as_deref() != Some(session_id) || parent_cancelled {
                return Err("stale or cancelled term session".to_string());
            }
        }
        let result = run_one_process_command(
            inner,
            session_id,
            &spec.task_id,
            &spec.region_id,
            &handle_id,
            command,
            renderer_tx,
        );
        let code = result?;
        if code != 0 {
            return Err(format!("process exited with code {code}"));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{sync::mpsc, time::Duration};

    #[cfg(target_os = "linux")]
    #[test]
    fn appimage_filters_only_its_own_library_tree() {
        let root = Path::new("/tmp/baas");
        let paths = "/tmp/baas/usr/lib/:/tmp/baas2/lib::/opt/lib:";
        assert_eq!(
            without_appdir(root, paths.as_ref()),
            Some("/tmp/baas2/lib:/opt/lib".into())
        );
        assert_eq!(without_appdir(root, "/tmp/baas/usr/share/pyshared/:".as_ref()), None);
    }

    /// Handles the script workflow.
    #[cfg(windows)]
    fn script(command: &str, display: &str) -> ScriptCommand {
        ScriptCommand {
            program: "powershell.exe".to_string(),
            args: vec![
                "-NoLogo".to_string(),
                "-NoProfile".to_string(),
                "-NonInteractive".to_string(),
                "-Command".to_string(),
                command.to_string(),
            ],
            display: display.to_string(),
            cwd: "./".to_string(),
            env: vec![],
            detached: false,
            detached_pid_file: None,
        }
    }

    /// Handles the script workflow.
    #[cfg(not(windows))]
    fn script(command: &str, display: &str) -> ScriptCommand {
        ScriptCommand {
            program: "/bin/sh".to_string(),
            args: vec!["-c".to_string(), command.to_string()],
            display: display.to_string(),
            cwd: ".".to_string(),
            env: vec![],
            detached: false,
            detached_pid_file: None,
        }
    }

    /// Handles the success script workflow.
    #[cfg(windows)]
    fn success_script() -> ScriptCommand {
        script("Write-Output ok; exit 0", "success")
    }

    /// Handles the success script workflow.
    #[cfg(not(windows))]
    fn success_script() -> ScriptCommand {
        script("printf 'ok\\n'; exit 0", "success")
    }

    /// Handles the failure script workflow.
    fn failure_script() -> ScriptCommand {
        script("exit 7", "failure")
    }

    /// Handles the output script workflow.
    #[cfg(windows)]
    fn output_script(text: &str, display: &str) -> ScriptCommand {
        script(&format!("Write-Output {text}; exit 0"), display)
    }

    /// Handles the output script workflow.
    #[cfg(not(windows))]
    fn output_script(text: &str, display: &str) -> ScriptCommand {
        script(&format!("printf '{text}\\n'; exit 0"), display)
    }

    /// Handles the active state workflow.
    fn active_state() -> Arc<Mutex<TermState>> {
        Arc::new(Mutex::new(TermState {
            current_session_id: Some("session".to_string()),
            rows: 24,
            cols: 80,
            ..TermState::default()
        }))
    }

    /// Returns the create process task maps script metadata result.
    #[test]
    fn create_process_task_maps_script_metadata() {
        let spec = create_process_task(
            "task",
            "region",
            2,
            "Build",
            ScriptCommand {
                program: "program".to_string(),
                args: vec!["arg".to_string()],
                display: "program arg".to_string(),
                cwd: ".".to_string(),
                env: vec![],
                detached: false,
                detached_pid_file: None,
            },
        );

        assert_eq!(spec.task_id, "task");
        assert_eq!(spec.region_id, "region");
        assert_eq!(spec.step_index, 2);
        assert_eq!(spec.step_total, 4);
        assert_eq!(spec.name, "Build");
        assert_eq!(spec.command, "program arg");
        assert_eq!(spec.program, "program");
        assert_eq!(spec.args, ["arg"]);
    }

    /// Handles the detects device status report within and across chunks workflow.
    #[test]
    fn detects_device_status_report_within_and_across_chunks() {
        let mut tail = Vec::new();

        assert!(!contains_device_status_report(&mut tail, b"abc\x1b["));
        assert!(contains_device_status_report(&mut tail, b"6nxyz"));

        let mut tail = Vec::new();
        assert!(contains_device_status_report(&mut tail, b"\x1b[6n"));

        let mut tail = Vec::new();
        assert!(!contains_device_status_report(&mut tail, b"\x1b[5n"));
    }

    /// Verifies the spawn process task rejects stale sessions behavior.
    #[test]
    fn spawn_process_task_rejects_stale_sessions() {
        let inner = Arc::new(Mutex::new(TermState::default()));
        let (renderer_tx, renderer_rx) = mpsc::channel();
        let (completion_tx, _completion_rx) = mpsc::channel();
        let spec = create_process_task("task", "region", 1, "Noop", failure_script());

        let error =
            spawn_process_task(&inner, "session", spec, &renderer_tx, &completion_tx).unwrap_err();

        assert_eq!(error, "stale term session");
        assert!(renderer_rx.try_recv().is_err());
        assert!(inner.lock().unwrap().tasks.is_empty());
    }

    /// Verifies the run process and wait returns true for successful process behavior.
    #[test]
    fn run_process_and_wait_returns_true_for_successful_process() {
        let inner = active_state();
        let (renderer_tx, renderer_rx) = mpsc::channel();
        let (completion_tx, completion_rx) = mpsc::channel();
        let spec = create_process_task("success", "success-region", 1, "Success", success_script());

        assert!(run_process_and_wait(
            &inner,
            "session",
            spec,
            &renderer_tx,
            &completion_tx,
            &completion_rx
        ));

        assert!(matches!(
            renderer_rx.recv_timeout(Duration::from_secs(2)).unwrap(),
            RendererEvent::TaskStarted(_)
        ));
        assert!(inner.lock().unwrap().tasks.is_empty());
    }

    /// Handles the process task runs appended commands in same region workflow.
    #[test]
    fn process_task_runs_appended_commands_in_same_region() {
        let inner = active_state();
        let (renderer_tx, renderer_rx) = mpsc::channel();
        let (completion_tx, completion_rx) = mpsc::channel();
        let spec = create_process_task(
            "chain",
            "chain-region",
            1,
            "Chain",
            output_script("first", "first"),
        )
        .after(output_script("second", "second"));

        assert!(run_process_and_wait(
            &inner,
            "session",
            spec,
            &renderer_tx,
            &completion_tx,
            &completion_rx
        ));

        let mut output = String::new();
        loop {
            match renderer_rx.recv_timeout(Duration::from_secs(2)).unwrap() {
                RendererEvent::TaskStarted(spec) => {
                    assert_eq!(spec.region_id, "chain-region");
                }
                RendererEvent::Output {
                    region_id, chunk, ..
                } => {
                    assert_eq!(region_id, "chain-region");
                    output.push_str(&String::from_utf8_lossy(&chunk));
                }
                RendererEvent::TaskFinished { status, .. } => {
                    assert_eq!(status, STATUS_SUCCESS);
                    break;
                }
                _ => {}
            }
        }

        assert!(output.contains("first"));
        assert!(output.contains("second"));
        assert!(inner.lock().unwrap().tasks.is_empty());
    }

    /// Handles the detached process task writes pid file and finishes workflow.
    #[test]
    fn detached_process_task_writes_pid_file_and_finishes() {
        let inner = active_state();
        let (renderer_tx, renderer_rx) = mpsc::channel();
        let (completion_tx, completion_rx) = mpsc::channel();
        let pid_file =
            std::env::temp_dir().join(format!("baas-term-detached-{}.pid", uuid::Uuid::new_v4()));
        #[cfg(not(windows))]
        let mut script = script(
            "printf 'stdout marker\n'; printf 'stderr marker\n' >&2",
            "detach",
        );
        #[cfg(windows)]
        let mut script = script(
            "Write-Output 'stdout marker'; [Console]::Error.WriteLine('stderr marker')",
            "detach",
        );
        script.detached = true;
        script.detached_pid_file = Some(pid_file.to_string_lossy().to_string());
        let spec = create_process_task("detached", "detached-region", 1, "Detached", script);

        assert!(run_process_and_wait(
            &inner,
            "session",
            spec,
            &renderer_tx,
            &completion_tx,
            &completion_rx
        ));

        let pid = std::fs::read_to_string(&pid_file).unwrap();
        assert!(pid.trim().parse::<u32>().unwrap() > 0);
        let _ = std::fs::remove_file(pid_file);
        let mut saw_start = false;
        let mut saw_detached_output = false;
        let mut output = String::new();
        let started = std::time::Instant::now();
        // Cold PowerShell startup on shared Windows runners can exceed 15 seconds.
        while started.elapsed() < Duration::from_secs(30) {
            match renderer_rx.recv_timeout(Duration::from_millis(100)) {
                Ok(RendererEvent::TaskStarted(_)) => saw_start = true,
                Ok(RendererEvent::Output {
                    region_id, chunk, ..
                }) => {
                    assert_eq!(region_id, "detached-region");
                    output.push_str(&String::from_utf8_lossy(&chunk));
                    saw_detached_output = output.contains("Detached process started with pid");
                }
                Ok(_) => {}
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
            if saw_start
                && saw_detached_output
                && output.contains("stdout marker")
                && output.contains("stderr marker")
            {
                break;
            }
        }
        assert!(saw_start, "missing task start; output: {output:?}");
        assert!(
            saw_detached_output,
            "missing PID message; output: {output:?}"
        );
        assert!(
            output.contains("stdout marker"),
            "missing stdout: {output:?}"
        );
        assert!(
            output.contains("stderr marker"),
            "missing stderr: {output:?}"
        );
        assert!(inner.lock().unwrap().tasks.is_empty());
    }

    /// Verifies the run process and wait returns false for failed process behavior.
    #[test]
    fn run_process_and_wait_returns_false_for_failed_process() {
        let inner = active_state();
        let (renderer_tx, _renderer_rx) = mpsc::channel();
        let (completion_tx, completion_rx) = mpsc::channel();
        let spec = create_process_task("failure", "failure-region", 1, "Failure", failure_script());

        assert!(!run_process_and_wait(
            &inner,
            "session",
            spec,
            &renderer_tx,
            &completion_tx,
            &completion_rx
        ));
        assert!(inner.lock().unwrap().tasks.is_empty());
    }
}
