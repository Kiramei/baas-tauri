//! End-to-end updater workflow orchestration.

use crate::{
    BackendUpdateMode, GitBackend, OutputSink, OutputStyle, RepositoryKind, UpdateStatus,
    UpdaterError, UpdaterResult, WorkflowOptions,
    backend_source::{BackendSource, installed_version},
    config::{ConfigManager, UpdaterConfig, resolve_install_root},
    environ::{
        CommandSpec, EnvironmentManager, EnvironmentSourceKind, HttpSourceProbe, RealProcessRunner,
        ReqwestDownloader, cleanup_uv_cache_after_sync, ensure_uv_installed_from,
        launch_backend_command, launch_backend_pipe_command, launch_backend_shm_command,
        managed_python_configured, requirements_compile_cached, requirements_path,
        save_requirements_cache, uses_managed_runtime, uv_compile_command_with_index,
        uv_executable, uv_python_install_command_with_mirror, uv_sync_command_with_index,
        uv_venv_command, validate_backend_shm_support, with_cpython_install_mirror,
        with_environment_source_failover,
    },
    legacy_ui, mirrorc_credentials,
    mirrorc::{MirrorCClient, MirrorUpdateRequest, ReqwestMirrorHttp},
    repo::{
        GitExecutor, GitHttpSourceProbe, GitSourceProbe, GitUpdateGuard, RealGitExecutor,
        RepoManager, RepoSyncOptions, local_workspace_error,
    },
};
use baas_term::{
    common::{session_is_current, wait_for_completions},
    processor::{
        ScriptCommand, capture_detached_process_output, run_piped_command, run_process_and_wait,
        run_process_commands,
    },
    threader::{
        ThreadOutput, ThreadTaskOutcome, spawn_thread_task, spawn_thread_task_with_outcome,
    },
    types::{RendererEvent, TaskCompletion, TaskSpec, TermState, WorkflowPlan},
    workflow::{WorkflowBuilder, WorkflowTask},
};
use std::{
    fs,
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    path::{Path, PathBuf},
    process::{Child, Command, ExitStatus, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
        mpsc::Sender,
    },
    thread,
    time::{Duration, Instant},
};

/// Maximum time to wait for a newly launched backend to serve `/auth/remember`.
///
/// First-run cold starts after a fresh `.venv` sync, antivirus/XProtect scans,
/// or startup under heavy emulator load on lower-spec devices can far exceed 30s.
/// Real startup crashes still fail immediately via [`SpawnedBackend::check_exited`].
pub const BACKEND_READY_TIMEOUT: Duration = Duration::from_secs(300);

const BACKEND_READY_SLOW_HINT_AFTER: Duration = Duration::from_secs(15);
const BACKEND_READY_POLL_INTERVAL: Duration = Duration::from_millis(20);
const BACKEND_TERMINATE_GRACE_BUDGET: Duration = Duration::from_secs(3);
const BACKEND_TERMINATE_FORCE_BUDGET: Duration = Duration::from_secs(2);
const BACKEND_TERMINATE_POLL_INTERVAL: Duration = Duration::from_millis(25);

/// Cleanup owns only the unique staging directory created by this run.
/// In particular, a configured tmp_path or a pre-existing main-repo is never disposable.
#[derive(Debug, Default)]
pub struct WorkflowCleanupState {
    staging: Option<tempfile::TempDir>,
}

impl WorkflowCleanupState {
    fn staging_dir(&mut self, parent: &Path) -> UpdaterResult<&Path> {
        if self.staging.is_none() {
            fs::create_dir_all(parent)?;
            self.staging = Some(
                tempfile::Builder::new()
                    .prefix("baas-")
                    .tempdir_in(parent)?,
            );
        }
        Ok(self.staging.as_ref().unwrap().path())
    }

    /// Consume ownership so subsequent aborts cannot remove a reused path.
    pub fn cleanup(&mut self) -> UpdaterResult<Vec<PathBuf>> {
        let Some(staging) = self.staging.take() else {
            return Ok(Vec::new());
        };
        let path = staging.path().to_owned();
        staging.close()?;
        Ok(vec![path])
    }
}

/// Creates an empty workflow cleanup registry.
pub fn new_workflow_cleanup_state() -> Arc<Mutex<WorkflowCleanupState>> {
    Arc::new(Mutex::new(WorkflowCleanupState::default()))
}

/// Runs cleanup for a shared workflow cleanup registry.
pub fn cleanup_workflow_state(
    cleanup_state: &Arc<Mutex<WorkflowCleanupState>>,
) -> UpdaterResult<Vec<PathBuf>> {
    cleanup_state
        .lock()
        .map_err(|_| UpdaterError::Workflow("workflow cleanup lock poisoned".to_string()))?
        .cleanup()
}

/// Workflow service abstraction used by tests.
pub trait WorkflowServices: Send + Sync {
    /// Updates one repository using Git or MirrorC based on configuration.
    fn update_repository(
        &self,
        kind: RepositoryKind,
        config: &UpdaterConfig,
        target_dir: &Path,
        ranking_path: &Path,
        source: BackendSource,
        expected_version: Option<&str>,
        output: &(dyn OutputSink + Send + Sync),
    ) -> UpdaterResult<RepositoryOutcome>;

    /// Prepares UV/Python.
    fn prepare_environment(
        &self,
        config: &UpdaterConfig,
        output: &(dyn OutputSink + Send + Sync),
    ) -> UpdaterResult<()>;

    /// Synchronizes dependencies.
    fn sync_dependencies(
        &self,
        config: &UpdaterConfig,
        output: &(dyn OutputSink + Send + Sync),
    ) -> UpdaterResult<()>;

    /// Launches the backend.
    fn launch_backend(
        &self,
        config: &UpdaterConfig,
        output: &(dyn OutputSink + Send + Sync),
    ) -> UpdaterResult<()>;
}

/// Repository update outcome used by workflow services.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepositoryOutcome {
    /// Repository kind.
    pub kind: RepositoryKind,
    /// Update status.
    pub status: UpdateStatus,
    /// SHA/version after update.
    pub sha: String,
}

/// Real workflow services.
#[derive(Debug, Clone, Copy, Default)]
pub struct RealWorkflowServices;

impl WorkflowServices for RealWorkflowServices {
    /// Performs the update repository operation.
    fn update_repository(
        &self,
        kind: RepositoryKind,
        config: &UpdaterConfig,
        target_dir: &Path,
        ranking_path: &Path,
        source: BackendSource,
        expected_version: Option<&str>,
        output: &(dyn OutputSink + Send + Sync),
    ) -> UpdaterResult<RepositoryOutcome> {
        if source == BackendSource::MirrorChyan {
            let current_version = if target_dir.join("main.service.py").is_file() {
                installed_version(target_dir, &config.general.current_baas_sha).unwrap_or_default()
            } else {
                String::new()
            };
            let mirror = MirrorCClient::new(ReqwestMirrorHttp);
            let result = mirror.sync_repository(
                &MirrorUpdateRequest {
                    kind,
                    channel: config.general.channel,
                    current_version: &current_version,
                    cdk: &config.general.mirrorc_cdk,
                    target_dir,
                },
                expected_version,
                output,
            )?;
            if result.status != UpdateStatus::Skipped {
                remove_git_metadata_if_present(target_dir, output)?;
            }
            return Ok(RepositoryOutcome {
                kind,
                status: result.status,
                sha: result.version,
            });
        }

        let executor = RealGitExecutor;
        let repo = RepoManager::new(executor);
        let options = RepoSyncOptions {
            kind,
            channel: config.general.channel,
            target_dir: target_dir.to_path_buf(),
            ranking_path: Some(ranking_path.to_path_buf()),
            git_backend: config.general.git_backend,
            expected_sha: expected_git_sha(expected_version)?,
        };
        let result = if let Some(url) = source.git_url() {
            repo.sync_from(&options, url, output)?
        } else if config.general.git_backend == GitBackend::Git2
            || (config.general.git_backend == GitBackend::Auto && !executor.has_cli())
        {
            repo.sync(&options, &GitHttpSourceProbe, output)?
        } else {
            repo.sync(&options, &GitSourceProbe, output)?
        };
        Ok(RepositoryOutcome {
            kind,
            status: result.status,
            sha: result.sha,
        })
    }

    /// Handles the prepare environment workflow.
    fn prepare_environment(
        &self,
        config: &UpdaterConfig,
        output: &(dyn OutputSink + Send + Sync),
    ) -> UpdaterResult<()> {
        let ranking_dir = environment_ranking_dir(config);
        EnvironmentManager::new(RealProcessRunner, ReqwestDownloader).prepare_with_ranking(
            config,
            Some(&ranking_dir),
            output,
        )
    }

    /// Performs the sync dependencies operation.
    fn sync_dependencies(
        &self,
        config: &UpdaterConfig,
        output: &(dyn OutputSink + Send + Sync),
    ) -> UpdaterResult<()> {
        let ranking_dir = environment_ranking_dir(config);
        EnvironmentManager::new(RealProcessRunner, ReqwestDownloader)
            .sync_dependencies_with_ranking(config, Some(&ranking_dir), output)
    }

    /// Handles the launch backend workflow.
    fn launch_backend(
        &self,
        config: &UpdaterConfig,
        output: &(dyn OutputSink + Send + Sync),
    ) -> UpdaterResult<()> {
        let port = available_port()?;
        EnvironmentManager::new(RealProcessRunner, ReqwestDownloader)
            .launch_backend(config, port, output)
    }
}

#[derive(Debug, Clone)]
struct RepositoryJob {
    target_dir: PathBuf,
    final_dir: PathBuf,
    needs_move: bool,
}

/// Returns the load manager result.
fn load_manager(options: &WorkflowOptions) -> UpdaterResult<ConfigManager> {
    let mut manager = if let Some(path) = &options.config_path {
        ConfigManager::load_from(path)?
    } else {
        ConfigManager::load_default_path()?
    };
    let base = manager
        .config_path
        .parent()
        .ok_or_else(|| UpdaterError::Config("Missing parent directory for setup.toml".into()))?;
    let path = options
        .install_path
        .as_deref()
        .unwrap_or_else(|| Path::new(&manager.config.paths.baas_root_path));
    manager.config.paths.baas_root_path = resolve_install_root(base, path)?
        .to_string_lossy()
        .into_owned();
    Ok(manager)
}

fn expected_git_sha(version: Option<&str>) -> UpdaterResult<Option<git2::Oid>> {
    version
        .map(|version| {
            git2::Oid::from_str(version).map_err(|_| {
                UpdaterError::VersionUnavailable(format!("Invalid checked backend SHA {version}"))
            })
        })
        .transpose()
}

fn configured_repository_source(config: &UpdaterConfig, kind: RepositoryKind) -> BackendSource {
    if kind == RepositoryKind::Cpp {
        return BackendSource::Auto;
    }
    BackendSource::configured(
        config,
        config.general.channel,
        !config.general.mirrorc_cdk.trim().is_empty(),
    )
}

fn repository_job(
    config: &UpdaterConfig,
    kind: RepositoryKind,
    cleanup: &mut WorkflowCleanupState,
) -> UpdaterResult<RepositoryJob> {
    let root = config.baas_root();
    let final_dir = match kind {
        RepositoryKind::Main => root,
        RepositoryKind::Cpp => root.join("core/ocr/baas_ocr_client/bin"),
    };
    let needs_move = !config.general.no_update
        && configured_repository_source(config, kind) != BackendSource::MirrorChyan
        && !final_dir.join(".git").try_exists()?;
    let target_dir = if needs_move {
        cleanup
            .staging_dir(&config.tmp_dir())?
            .join(format!("{}-repo", kind.as_str()))
    } else {
        final_dir.clone()
    };
    Ok(RepositoryJob {
        target_dir,
        final_dir,
        needs_move,
    })
}

/// Handles the skipped repository outcome workflow.
fn skipped_repository_outcome(kind: RepositoryKind, config: &UpdaterConfig) -> RepositoryOutcome {
    let sha = match kind {
        RepositoryKind::Main => config.general.current_baas_sha.clone(),
        RepositoryKind::Cpp => config.general.current_baas_cpp_sha.clone(),
    };
    RepositoryOutcome {
        kind,
        status: UpdateStatus::Skipped,
        sha,
    }
}

/// Performs the finalize job operation.
fn finalize_job(job: &RepositoryJob) -> UpdaterResult<()> {
    if !job.needs_move {
        return Ok(());
    }
    let metadata = job.target_dir.join(".git");
    let destination = job.final_dir.join(".git");
    if !metadata.is_dir() || destination.try_exists()? {
        return Err(local_workspace_error(
            &destination,
            "Cannot safely install staged Git metadata",
        ));
    }
    crate::mirrorc::install_dir_contents(&job.target_dir, &job.final_dir, true)?;
    // Publish Git metadata last. An interrupted merge must not look up-to-date.
    if let Err(error) = fs::rename(&metadata, &destination) {
        if error.kind() != std::io::ErrorKind::CrossesDevices {
            return Err(local_workspace_error(&destination, error));
        }
        let local = tempfile::tempdir_in(&job.final_dir)?;
        copy_dir(&metadata, local.path())?;
        fs::rename(local.path(), destination)?;
    }
    Ok(())
}

/// Performs the remove git metadata if present operation.
fn remove_git_metadata_if_present(
    target_dir: &Path,
    output: &(dyn OutputSink + Send + Sync),
) -> UpdaterResult<()> {
    let git_path = target_dir.join(".git");
    if !git_path.exists() {
        return Ok(());
    }
    output.line(
        OutputStyle::Info,
        &format!(
            "Removing Git metadata from MirrorC-managed directory: {}",
            git_path.display()
        ),
    );
    if git_path.is_dir() {
        fs::remove_dir_all(git_path)?;
    } else {
        fs::remove_file(git_path)?;
    }
    Ok(())
}

/// Performs the copy dir operation.
fn copy_dir(source: &Path, target: &Path) -> std::io::Result<()> {
    fs::create_dir_all(target)?;
    for entry in fs::read_dir(source)? {
        let entry = entry?;
        let source_path = entry.path();
        let target_path = target.join(entry.file_name());
        if source_path.is_dir() {
            copy_dir(&source_path, &target_path)?;
        } else {
            fs::copy(&source_path, target_path)?;
        }
    }
    Ok(())
}

/// Handles the available port workflow.
fn available_port() -> UpdaterResult<u16> {
    let listener = TcpListener::bind("127.0.0.1:0")
        .map_err(|error| UpdaterError::Workflow(error.to_string()))?;
    listener
        .local_addr()
        .map(|address| address.port())
        .map_err(|error| UpdaterError::Workflow(error.to_string()))
}

/// Handles the environment ranking dir workflow.
fn environment_ranking_dir(config: &UpdaterConfig) -> PathBuf {
    config.source_ranking_dir()
}

#[derive(Default)]
struct TerminalWorkflowState {
    manager: Option<ConfigManager>,
    private_mirrorc_cdk: Option<String>,
    legacy_migration: bool,
    backend_update: BackendUpdateMode,
    main_job: Option<RepositoryJob>,
    legacy_git_job: Option<RepositoryJob>,
    cpp_job: Option<RepositoryJob>,
    ranking_dir: Option<PathBuf>,
    main_outcome: Option<RepositoryOutcome>,
    cpp_outcome: Option<RepositoryOutcome>,
    cpython_mirror: Option<String>,
    pypi_index: Option<String>,
    dependencies_changed: Option<bool>,
}

struct TerminalStageContext<'a> {
    inner: &'a Arc<Mutex<TermState>>,
    session_id: &'a str,
    renderer_tx: &'a Sender<RendererEvent>,
    completion_tx: &'a Sender<TaskCompletion>,
    completion_rx: &'a mpsc::Receiver<TaskCompletion>,
    workflow_plan: &'a WorkflowPlan,
}

/// Runs environment commands through the same session-owned PTY as Git tasks.
#[derive(Clone)]
struct TerminalProcessContext {
    inner: Arc<Mutex<TermState>>,
    session_id: String,
    renderer_tx: Sender<RendererEvent>,
    workflow_plan: WorkflowPlan,
}

impl TerminalProcessContext {
    fn new(context: &TerminalStageContext<'_>) -> Self {
        Self {
            inner: Arc::clone(context.inner),
            session_id: context.session_id.to_string(),
            renderer_tx: context.renderer_tx.clone(),
            workflow_plan: context.workflow_plan.clone(),
        }
    }

    fn run(
        &self,
        command: &CommandSpec,
        output: &ThreadOutput,
        cancelled: &AtomicBool,
    ) -> UpdaterResult<()> {
        if cancelled.load(Ordering::Relaxed) || !session_is_current(&self.inner, &self.session_id) {
            return Err(UpdaterError::Cancelled);
        }
        let spec = planned_direct_process_task(&self.workflow_plan, &output.task_id, command);
        output.line(OutputStyle::Info, &format!("Running {}", spec.command));
        // The PTY only returns an exit code. For uv pip use the existing
        // cancellable pipe runner, which also retains a bounded stderr tail.
        let result = if crate::environ::appimage_pip(command) {
            baas_term::processor::run_piped_command_status(
                &self.inner,
                &self.session_id,
                &output.task_id,
                &output.region_id,
                direct_script(command),
                &self.renderer_tx,
            )
            .map_err(|error| UpdaterError::Local(format!("Cannot run uv: {error}")))
            .and_then(|(code, stderr)| match code {
                0 => Ok(()),
                _ => Err(crate::environ::pip_failure(
                    &String::from_utf8_lossy(&stderr),
                    &format!("exit code {code}"),
                )),
            })
        } else {
            run_process_commands(&self.inner, &self.session_id, spec, &self.renderer_tx)
                .map_err(UpdaterError::Environment)
        };
        if cancelled.load(Ordering::Relaxed) || !session_is_current(&self.inner, &self.session_id) {
            return Err(UpdaterError::Cancelled);
        }
        result
    }
}

/// Runs the BAAS updater workflow as a `baas-term` task graph.
///
/// This is the integration entry point intended for the Tauri app. It mirrors
/// the orchestration style in `crates/baas-term`: configuration and
/// Rust-native work run as thread tasks, while Git CLI and UV commands run as
/// PTY-backed process tasks so their output is captured by the terminal UI.
pub fn run_terminal_workflow_flow(
    inner: Arc<Mutex<TermState>>,
    session_id: String,
    renderer_tx: Sender<RendererEvent>,
    options: WorkflowOptions,
    cleanup_state: Arc<Mutex<WorkflowCleanupState>>,
) {
    let (completion_tx, completion_rx) = mpsc::channel::<TaskCompletion>();
    let state = Arc::new(Mutex::new(TerminalWorkflowState::default()));
    let workflow_plan = terminal_workflow_plan_with_migration(options.legacy_migration_dir.is_some());
    let _ = renderer_tx.send(RendererEvent::WorkflowPlanned(workflow_plan.clone()));
    let context = TerminalStageContext {
        inner: &inner,
        session_id: &session_id,
        renderer_tx: &renderer_tx,
        completion_tx: &completion_tx,
        completion_rx: &completion_rx,
        workflow_plan: &workflow_plan,
    };

    let config_spec = planned_thread_task(context.workflow_plan, "updater-config");
    if spawn_thread_task(
        &inner,
        &session_id,
        config_spec,
        &renderer_tx,
        &completion_tx,
        TerminalConfigArgs {
            options: options.clone(),
            state: Arc::clone(&state),
            cleanup_state: Arc::clone(&cleanup_state),
        },
        terminal_config_task,
    )
    .is_err()
        || !wait_for_task(&completion_rx, "updater-config")
    {
        fail_terminal_session(&inner, &session_id, &renderer_tx, &cleanup_state);
        return;
    }

    if !run_terminal_update_and_prepare_stage(
        &inner,
        &session_id,
        &renderer_tx,
        &workflow_plan,
        Arc::clone(&state),
    ) {
        fail_terminal_session(&inner, &session_id, &renderer_tx, &cleanup_state);
        return;
    }

    let finalize_spec = planned_thread_task(&workflow_plan, "updater-finalize-repos");
    if spawn_thread_task(
        &inner,
        &session_id,
        finalize_spec,
        &renderer_tx,
        &completion_tx,
        Arc::clone(&state),
        terminal_finalize_repos_task,
    )
    .is_err()
        || !wait_for_task(&completion_rx, "updater-finalize-repos")
    {
        fail_terminal_session(&inner, &session_id, &renderer_tx, &cleanup_state);
        return;
    }

    let _ = cleanup_workflow_state(&cleanup_state);
    let completed = run_terminal_dependency_stage(&context, Arc::clone(&state))
        && match terminal_config(&state) {
            Ok(config) => {
                run_terminal_legacy_migration(&context, &options, &state, &config)
                    && run_terminal_launch_stage(
                        &context,
                        config,
                        options.launch,
                        options.pipe_name.as_deref(),
                        options.shm_name.as_deref(),
                    )
            }
            Err(_) => false,
        };
    if !completed {
        fail_terminal_session(&inner, &session_id, &renderer_tx, &cleanup_state);
        return;
    }

    finish_terminal_session(&inner, &session_id, &renderer_tx, true);
}

/// Handles the terminal workflow plan workflow.
pub fn terminal_workflow_plan() -> WorkflowPlan {
    terminal_workflow_plan_with_migration(false)
}

pub(crate) fn terminal_workflow_plan_with_migration(legacy_migration: bool) -> WorkflowPlan {
    let plan = WorkflowBuilder::new()
        .thread_task(
            "updater-config",
            "updater-config",
            "Config Migration",
            "Load and migrate setup.toml, then plan repository targets.",
            "load and migrate setup.toml",
        )
        .parallel(vec![
            WorkflowTask::new(
                "main-repository",
                "main-repository",
                "Main Repository",
                "Clone or update the main BAAS repository.",
                "git or MirrorC main repository sync",
            ),
            WorkflowTask::new(
                "cpp-repository",
                "cpp-repository",
                "Cpp Repository",
                "Clone or update the Cpp/OCR prebuild repository.",
                "git or MirrorC cpp repository sync",
            ),
            WorkflowTask::new(
                "uv-install",
                "uv-install",
                "Install UV",
                "Download and extract UV when it is missing.",
                "download and extract uv",
            ),
        ])
        .task_after(
            &["uv-install"],
            WorkflowTask::new(
                "cpython-source-ranking",
                "cpython-source-ranking",
                "Install CPython",
                "Select a CPython mirror and install managed Python.",
                "select source and install python",
            ),
        )
        .task_after(
            &["main-repository", "cpp-repository"],
            WorkflowTask::new(
                "git-record-sha",
                "git-record-sha",
                "Record Git Versions",
                "Read local repository versions after Git CLI updates.",
                "read local git sha",
            ),
        )
        .task_after(
            &["cpython-source-ranking"],
            WorkflowTask::new(
                "uv-python-install",
                "uv-python-install",
                "Install Python",
                "Install the configured managed Python runtime through UV.",
                "uv python install",
            ),
        )
        .task_after(
            &["uv-python-install"],
            WorkflowTask::new(
                "uv-venv",
                "uv-venv",
                "Create Venv",
                "Create the managed virtual environment.",
                "uv venv",
            ),
        )
        .task_after(
            &["git-record-sha", "uv-venv"],
            WorkflowTask::new(
                "updater-finalize-repos",
                "updater-finalize-repos",
                "Finalize Repositories",
                "Move fresh clones into place and persist versions.",
                "move repositories and persist versions",
            ),
        )
        .thread_task(
            "pypi-source-ranking",
            "pypi-source-ranking",
            "PyPI Source",
            "Benchmark PyPI indexes before dependency sync.",
            "rank pypi sources",
        )
        .process_task(
            "uv-compile",
            "uv-compile",
            "Compile Dependencies",
            "Generate the dependency lock file when requirements changed.",
            "uv pip compile",
        )
        .process_task(
            "uv-sync",
            "uv-sync",
            "Sync Dependencies",
            "If it takes too long time, restart by clicking the red button.",
            "uv pip sync",
        )
        .thread_task(
            "uv-cache-clean",
            "uv-cache-clean",
            "Clean UV Cache",
            "Release this installation's package cache after dependencies are ready.",
            "uv cache clean",
        );
    let plan = if legacy_migration {
        plan.thread_task(
            "legacy-migration",
            "legacy-migration",
            "Migrate Legacy Configuration",
            "Restore the legacy profiles before starting the backend.",
            "restore legacy config snapshot",
        )
    } else {
        plan
    };
    plan.serial(vec![
        WorkflowTask::new(
            "launch-backend",
            "launch-backend",
            "Launch Backend",
            "Start the backend service and wait for it to accept connections.",
            "spawn backend service",
        )
        .without_running_region_limit(),
    ])
    .build()
}

/// Handles the planned thread task workflow.
fn planned_thread_task(plan: &WorkflowPlan, task_id: &str) -> TaskSpec {
    let node = plan.node(task_id).expect("workflow task missing from plan");
    TaskSpec {
        task_id: node.task_id.clone(),
        region_id: node.region_id.clone(),
        step_index: node.step_index,
        step_total: node.step_total,
        name: node.name.clone(),
        command: node.command.clone(),
        program: String::new(),
        args: Vec::new(),
        cwd: ".".to_string(),
        env: Vec::new(),
        detached: false,
        detached_pid_file: None,
        after: Vec::new(),
        running_region_max_lines: node.running_region_max_lines,
        running_region_unlimited: node.running_region_unlimited,
    }
}

/// Handles the planned process task workflow.
fn planned_process_task(plan: &WorkflowPlan, task_id: &str, script: ScriptCommand) -> TaskSpec {
    let node = plan.node(task_id).expect("workflow task missing from plan");
    TaskSpec {
        task_id: node.task_id.clone(),
        region_id: node.region_id.clone(),
        step_index: node.step_index,
        step_total: node.step_total,
        name: node.name.clone(),
        command: script.display,
        program: script.program,
        args: script.args,
        cwd: script.cwd,
        env: script.env,
        detached: script.detached,
        detached_pid_file: script.detached_pid_file,
        after: Vec::new(),
        running_region_max_lines: node.running_region_max_lines,
        running_region_unlimited: node.running_region_unlimited,
    }
}

/// Handles the planned direct process task workflow.
fn planned_direct_process_task(
    plan: &WorkflowPlan,
    task_id: &str,
    command: &CommandSpec,
) -> TaskSpec {
    planned_command_process_task(plan, task_id, command, direct_script)
}

/// Handles the planned command process task workflow.
fn planned_command_process_task(
    plan: &WorkflowPlan,
    task_id: &str,
    command: &CommandSpec,
    build_script: fn(&CommandSpec) -> ScriptCommand,
) -> TaskSpec {
    let mut scripts = command
        .command_sequence()
        .into_iter()
        .map(|command| build_script(&command));
    let first = scripts.next().unwrap_or_else(|| build_script(command));
    let mut spec = planned_process_task(plan, task_id, first);
    for script in scripts {
        spec = spec.after(script);
    }
    spec
}

/// Performs the run terminal update and prepare stage operation.
fn run_terminal_update_and_prepare_stage(
    inner: &Arc<Mutex<TermState>>,
    session_id: &str,
    renderer_tx: &Sender<RendererEvent>,
    workflow_plan: &WorkflowPlan,
    state: Arc<Mutex<TerminalWorkflowState>>,
) -> bool {
    let (repo_completion_tx, repo_completion_rx) = mpsc::channel::<TaskCompletion>();
    let (prepare_completion_tx, prepare_completion_rx) = mpsc::channel::<TaskCompletion>();

    thread::scope(|scope| {
        let repo_inner = Arc::clone(inner);
        let repo_renderer_tx = renderer_tx.clone();
        let repo_state = Arc::clone(&state);
        let repo_session_id = session_id.to_string();
        let repo_handle = scope.spawn(move || {
            let context = TerminalStageContext {
                inner: &repo_inner,
                session_id: &repo_session_id,
                renderer_tx: &repo_renderer_tx,
                completion_tx: &repo_completion_tx,
                completion_rx: &repo_completion_rx,
                workflow_plan,
            };
            run_terminal_repo_stage(&context, repo_state)
        });

        let prepare_inner = Arc::clone(inner);
        let prepare_renderer_tx = renderer_tx.clone();
        let prepare_state = state;
        let prepare_session_id = session_id.to_string();
        let prepare_handle = scope.spawn(move || {
            let context = TerminalStageContext {
                inner: &prepare_inner,
                session_id: &prepare_session_id,
                renderer_tx: &prepare_renderer_tx,
                completion_tx: &prepare_completion_tx,
                completion_rx: &prepare_completion_rx,
                workflow_plan,
            };
            run_terminal_environment_prepare_stage(&context, prepare_state)
        });

        repo_handle.join().unwrap_or(false) && prepare_handle.join().unwrap_or(false)
    })
}

struct TerminalConfigArgs {
    options: WorkflowOptions,
    state: Arc<Mutex<TerminalWorkflowState>>,
    cleanup_state: Arc<Mutex<WorkflowCleanupState>>,
}

/// Handles the terminal config task workflow.
fn terminal_config_task(
    output: ThreadOutput,
    cancelled: Arc<AtomicBool>,
    args: TerminalConfigArgs,
) -> Result<(), String> {
    if cancelled.load(Ordering::Relaxed) {
        return Err("config task cancelled".to_string());
    }
    output.with_spinner("configuration", "Configuration ready", |spinner| {
        spinner.set_detail("loading setup.toml");
        let mut manager = load_manager(&args.options).map_err(|error| error.message())?;
        let legacy_migration = args.options.legacy_migration_dir.as_deref();
        let private_mirrorc_cdk = if let Some(path) = legacy_migration {
            let prefs = legacy_ui::load(path).map_err(|error| error.message())?;
            let cdk = prefs.mirrorc_cdk.unwrap_or_default().trim().to_owned();
            manager.config.general.no_update = false;
            if !cdk.is_empty() {
                manager.config.general.channel = crate::UpdateChannel::Stable;
            }
            Some(cdk)
        } else {
            args.options
                .mirrorc_credential_dir
                .as_deref()
                .map(mirrorc_credentials::load)
                .transpose()?
        };
        let mut update_config = manager.config.clone();
        if let Some(cdk) = &private_mirrorc_cdk {
            update_config.general.mirrorc_cdk.clone_from(cdk);
            manager.config.general.mirrorc_cdk.clear();
        }
        let configured_source = configured_repository_source(&update_config, RepositoryKind::Main);
        spinner.set_detail("saving migrated configuration");
        manager.save().map_err(|error| error.message())?;
        fs::create_dir_all(manager.config.baas_root()).map_err(|error| error.to_string())?;
        let ranking_dir = environment_ranking_dir(&update_config);
        fs::create_dir_all(&ranking_dir).map_err(|error| error.to_string())?;

        spinner.set_detail("planning repository targets");
        let mut state = args
            .state
            .lock()
            .map_err(|_| "terminal workflow state lock poisoned".to_string())?;
        state.private_mirrorc_cdk = private_mirrorc_cdk;
        state.legacy_migration = legacy_migration.is_some();
        state.backend_update = match args.options.backend_update {
            BackendUpdateMode::Checked {
                channel,
                ref source,
                ..
            } if channel != update_config.general.channel
                || configured_source.checked(channel, source).is_none() =>
            {
                output.line(
                    OutputStyle::Warning,
                    "Backend update source changed after the check; keeping the installed version",
                );
                BackendUpdateMode::Resume
            }
            mode => mode,
        };
        update_config.general.no_update |= state.backend_update == BackendUpdateMode::Resume;
        let mut cleanup = args
            .cleanup_state
            .lock()
            .map_err(|_| "workflow cleanup lock poisoned".to_string())?;
        state.main_job = Some(
            repository_job(&update_config, RepositoryKind::Main, &mut cleanup)
                .map_err(|error| error.message())?,
        );
        state.cpp_job = Some(
            repository_job(&update_config, RepositoryKind::Cpp, &mut cleanup)
                .map_err(|error| error.message())?,
        );
        if legacy_migration.is_some()
            && configured_source == BackendSource::MirrorChyan
            && update_config.desktop.backend_update_source.is_none()
        {
            update_config.desktop.backend_update_source = Some("auto".into());
            state.legacy_git_job = Some(
                repository_job(&update_config, RepositoryKind::Main, &mut cleanup)
                    .map_err(|error| error.message())?,
            );
        }
        state.manager = Some(manager);
        state.ranking_dir = Some(ranking_dir);
        Ok(())
    })
}

/// Performs the run terminal repo stage operation.
fn run_terminal_repo_stage(
    context: &TerminalStageContext<'_>,
    state: Arc<Mutex<TerminalWorkflowState>>,
) -> bool {
    // All Git backends use RepoManager, including PTY CLI operations. Keeping a
    // second direct fetch/reset planner would bypass mirror validation/failover.
    run_terminal_thread_repo_stage(context, state, None)
}

/// Performs the run terminal thread repo stage operation.
fn run_terminal_thread_repo_stage(
    context: &TerminalStageContext<'_>,
    state: Arc<Mutex<TerminalWorkflowState>>,
    git_backend_override: Option<GitBackend>,
) -> bool {
    let main = planned_thread_task(context.workflow_plan, "main-repository");
    let cpp = planned_thread_task(context.workflow_plan, "cpp-repository");
    let main_id = main.task_id.clone();
    let cpp_id = cpp.task_id.clone();
    let main_spawn = spawn_thread_task_with_outcome(
        context.inner,
        context.session_id,
        main,
        context.renderer_tx,
        context.completion_tx,
        TerminalRepoArgs {
            kind: RepositoryKind::Main,
            state: Arc::clone(&state),
            git_backend_override,
            inner: Arc::clone(context.inner),
            session_id: context.session_id.to_string(),
            renderer_tx: context.renderer_tx.clone(),
            workflow_plan: context.workflow_plan.clone(),
        },
        terminal_repo_thread_task,
    );
    let cpp_spawn = spawn_thread_task_with_outcome(
        context.inner,
        context.session_id,
        cpp,
        context.renderer_tx,
        context.completion_tx,
        TerminalRepoArgs {
            kind: RepositoryKind::Cpp,
            state,
            git_backend_override,
            inner: Arc::clone(context.inner),
            session_id: context.session_id.to_string(),
            renderer_tx: context.renderer_tx.clone(),
            workflow_plan: context.workflow_plan.clone(),
        },
        terminal_repo_thread_task,
    );
    if main_spawn.is_err() || cpp_spawn.is_err() {
        return false;
    }
    let success =
        wait_for_completions(context.completion_rx, vec![main_id, cpp_id]).unwrap_or(false);
    let _ = context.renderer_tx.send(RendererEvent::FlushRegions {
        region_ids: vec!["main-repository".to_string(), "cpp-repository".to_string()],
    });
    success && session_is_current(context.inner, context.session_id)
}

struct TerminalRepoArgs {
    kind: RepositoryKind,
    state: Arc<Mutex<TerminalWorkflowState>>,
    git_backend_override: Option<GitBackend>,
    inner: Arc<Mutex<TermState>>,
    session_id: String,
    renderer_tx: mpsc::Sender<RendererEvent>,
    workflow_plan: WorkflowPlan,
}

struct TerminalGitExecutor<'a> {
    args: &'a TerminalRepoArgs,
    output: &'a ThreadOutput,
    cancelled: &'a AtomicBool,
}

impl TerminalGitExecutor<'_> {
    fn run(&self, command: &CommandSpec) -> UpdaterResult<()> {
        self.check_cancelled()?;
        let spec =
            planned_direct_process_task(&self.args.workflow_plan, &self.output.task_id, command);
        let result = run_process_commands(
            &self.args.inner,
            &self.args.session_id,
            spec,
            &self.args.renderer_tx,
        );
        self.check_cancelled()?;
        result.map_err(UpdaterError::Git)
    }
}

impl GitExecutor for TerminalGitExecutor<'_> {
    fn record_delivery(&self, url: &str, branch: &str, target: &Path) -> UpdaterResult<()> {
        self.check_cancelled()?;
        RealGitExecutor.record_delivery(url, branch, target)
    }
    fn check_cancelled(&self) -> UpdaterResult<()> {
        if self.cancelled.load(Ordering::Relaxed)
            || !session_is_current(&self.args.inner, &self.args.session_id)
        {
            Err(UpdaterError::Cancelled)
        } else {
            Ok(())
        }
    }
    fn has_cli(&self) -> bool {
        RealGitExecutor.has_cli()
    }
    fn clone_cli(&self, url: &str, branch: &str, target: &Path) -> UpdaterResult<()> {
        if crate::repo::git_cli_executable().is_none() {
            return Err(UpdaterError::Git(
                "git CLI executable not found".to_string(),
            ));
        }
        self.run(&git_clone_command(url, branch, target))
    }
    fn update_cli(
        &self,
        url: &str,
        branch: &str,
        target: &Path,
        expected_sha: Option<git2::Oid>,
    ) -> UpdaterResult<()> {
        if crate::repo::git_cli_executable().is_none() {
            return Err(UpdaterError::Git(
                "git CLI executable not found".to_string(),
            ));
        }
        let guard = GitUpdateGuard::capture(url, branch, target)?.with_expected_sha(expected_sha);
        self.run(&git_fetch_command(url, branch, target, "1"))?;
        if guard.validated_target(target)?.is_none() {
            self.run(&git_fetch_command(url, branch, target, "64"))?;
        }
        let verified = guard.require_target(target)?;
        self.check_cancelled()?;
        // Git for Windows can wait on an unlink retry prompt when stderr and
        // stdin are attached to a PTY, even with GIT_TERMINAL_PROMPT=0.
        let reset = direct_script(&git_reset_command(target, &verified.to_string()));
        let result = run_piped_command(
            &self.args.inner,
            &self.args.session_id,
            &self.output.task_id,
            &self.output.region_id,
            reset,
            &self.args.renderer_tx,
        );
        self.check_cancelled()?;
        result.map_err(|error| local_workspace_error(target, error))?;
        guard.record_success(target)
    }
    fn local_sha_cli(&self, target: &Path) -> UpdaterResult<String> {
        RealGitExecutor.local_sha_cli(target)
    }
    fn remote_sha(&self, url: &str, branch: &str) -> UpdaterResult<String> {
        RealGitExecutor.remote_sha(url, branch)
    }
    fn clone_git2(
        &self,
        url: &str,
        branch: &str,
        target: &Path,
        output: &(impl OutputSink + ?Sized),
    ) -> UpdaterResult<()> {
        RealGitExecutor.clone_git2(url, branch, target, output)
    }
    fn update_git2(
        &self,
        url: &str,
        branch: &str,
        target: &Path,
        expected_sha: Option<git2::Oid>,
        output: &(impl OutputSink + ?Sized),
    ) -> UpdaterResult<()> {
        RealGitExecutor.update_git2(url, branch, target, expected_sha, output)
    }
    fn local_sha_git2(&self, target: &Path) -> UpdaterResult<String> {
        RealGitExecutor.local_sha_git2(target)
    }
}

/// Handles the terminal repo thread task workflow.
fn terminal_repo_thread_task(
    output: ThreadOutput,
    cancelled: Arc<AtomicBool>,
    args: TerminalRepoArgs,
) -> Result<ThreadTaskOutcome, String> {
    if cancelled.load(Ordering::Relaxed) {
        return Err("repository task cancelled".to_string());
    }
    let (mut config, mut job, ranking_path, legacy_migration, backend_update) = {
        let state = args
            .state
            .lock()
            .map_err(|_| "terminal workflow state lock poisoned".to_string())?;
        let manager = state
            .manager
            .as_ref()
            .ok_or_else(|| "configuration not initialized".to_string())?;
        let job = match args.kind {
            RepositoryKind::Main => state.main_job.clone(),
            RepositoryKind::Cpp => state.cpp_job.clone(),
        }
        .ok_or_else(|| "repository job not initialized".to_string())?;
        let ranking_dir = state
            .ranking_dir
            .as_ref()
            .ok_or_else(|| "ranking directory not initialized".to_string())?;
        let mut config = manager.config.clone();
        if let Some(cdk) = &state.private_mirrorc_cdk {
            config.general.mirrorc_cdk.clone_from(cdk);
        }
        (
            config,
            job,
            ranking_dir.join(format!("{}.json", args.kind.as_str())),
            state.legacy_migration,
            state.backend_update.clone(),
        )
    };
    if let Some(git_backend) = args.git_backend_override {
        config.general.git_backend = git_backend;
        output.line(
            OutputStyle::Warning,
            &format!(
                "Retrying {} repository with {}",
                args.kind.as_str(),
                git_backend.as_str()
            ),
        );
    }
    let configured_source = configured_repository_source(&config, args.kind);
    let (source, expected_version) = match &backend_update {
        BackendUpdateMode::Checked {
            channel,
            version,
            source,
        } if args.kind == RepositoryKind::Main => {
            let selected_source = configured_source
                .checked(*channel, source)
                .ok_or_else(|| "Backend update source changed after the check".to_string())?;
            (selected_source, Some(version.as_str()))
        }
        _ => (configured_source, None),
    };
    let allow_legacy_cdk_fallback =
        legacy_migration && config.desktop.backend_update_source.is_none();
    let mut rejected_legacy_cdk = false;
    let mut skipped = config.general.no_update || backend_update == BackendUpdateMode::Resume;
    let outcome = if skipped {
        output.line(
            OutputStyle::Muted,
            &format!(
                "{} repository: using the installed version",
                args.kind.as_str()
            ),
        );
        skipped_repository_outcome(args.kind, &config)
    } else {
        output.line(
            OutputStyle::Info,
            &format!(
                "{} repository source: {}",
                args.kind.as_str(),
                source.name(),
            ),
        );
        let result = terminal_sync_repository(
            &args,
            &config,
            &job,
            &ranking_path,
            source,
            expected_version,
            &output,
            &cancelled,
        );
        let outcome = match result {
            Err(
                error @ (UpdaterError::VersionUnavailable(_)
                | UpdaterError::MirrorCCredential { .. }),
            ) if (expected_version.is_some()
                || (source == BackendSource::MirrorChyan && !allow_legacy_cdk_fallback))
                && job.final_dir.join("main.service.py").is_file() =>
            {
                output.line(
                    OutputStyle::Warning,
                    &format!("Keeping the installed backend: {}", error.message()),
                );
                skipped = true;
                Ok(skipped_repository_outcome(args.kind, &config))
            }
            Err(UpdaterError::MirrorCCredential { code, .. }) if allow_legacy_cdk_fallback => {
                output.line(
                    OutputStyle::Warning,
                    &format!("MirrorC rejected the legacy CDK (code {code}). Continuing with Git."),
                );
                rejected_legacy_cdk = true;
                config.general.mirrorc_cdk.clear();
                config.desktop.backend_update_source = Some("auto".into());
                job = args
                    .state
                    .lock()
                    .map_err(|_| "terminal workflow state lock poisoned".to_string())?
                    .legacy_git_job
                    .clone()
                    .ok_or("Missing legacy Git fallback target")?;
                terminal_sync_repository(
                    &args,
                    &config,
                    &job,
                    &ranking_path,
                    BackendSource::Auto,
                    None,
                    &output,
                    &cancelled,
                )
            }
            result => result,
        }
        .map_err(|error| error.message())?;
        output.line(
            OutputStyle::Success,
            &format!("{} repository ready", args.kind.as_str()),
        );
        outcome
    };
    if skipped {
        job.needs_move = false;
    }
    let mut state = args
        .state
        .lock()
        .map_err(|_| "terminal workflow state lock poisoned".to_string())?;
    match args.kind {
        RepositoryKind::Main => {
            state.main_outcome = Some(outcome);
            state.main_job = Some(job);
            if rejected_legacy_cdk {
                state.private_mirrorc_cdk = Some(String::new());
                if let Some(manager) = &mut state.manager {
                    manager.config.general.get_remote_sha_method.clear();
                }
            }
        }
        RepositoryKind::Cpp => {
            state.cpp_outcome = Some(outcome);
            state.cpp_job = Some(job);
        }
    }
    Ok(if skipped {
        ThreadTaskOutcome::Skipped
    } else {
        ThreadTaskOutcome::Success
    })
}

fn terminal_sync_repository(
    args: &TerminalRepoArgs,
    config: &UpdaterConfig,
    job: &RepositoryJob,
    ranking_path: &Path,
    source: BackendSource,
    expected_version: Option<&str>,
    output: &ThreadOutput,
    cancelled: &AtomicBool,
) -> UpdaterResult<RepositoryOutcome> {
    let executor = TerminalGitExecutor {
        args,
        output,
        cancelled,
    };
    executor.check_cancelled()?;
    let mirrorc = source == BackendSource::MirrorChyan;
    if expected_version.is_some()
        && !mirrorc
        && !job.needs_move
        && git2::Repository::open(&job.target_dir).is_err()
    {
        return Err(UpdaterError::VersionUnavailable(
            "Could not open the installed Git checkout for an automatic update".into(),
        ));
    }
    if mirrorc || config.general.git_backend == GitBackend::Git2 || !executor.has_cli() {
        return RealWorkflowServices.update_repository(
            args.kind,
            config,
            &job.target_dir,
            ranking_path,
            source,
            expected_version,
            output,
        );
    }
    let repository = RepoManager::new(executor);
    let options = RepoSyncOptions {
        kind: args.kind,
        channel: config.general.channel,
        target_dir: job.target_dir.clone(),
        ranking_path: Some(ranking_path.to_owned()),
        git_backend: config.general.git_backend,
        expected_sha: expected_git_sha(expected_version)?,
    };
    let result = match source.git_url() {
        Some(url) => repository.sync_from(&options, url, output)?,
        None => repository.sync(&options, &GitSourceProbe, output)?,
    };
    Ok(RepositoryOutcome {
        kind: args.kind,
        status: result.status,
        sha: result.sha,
    })
}

/// Handles the git clone command workflow.
fn git_clone_command(url: &str, branch: &str, target_dir: &Path) -> CommandSpec {
    git_cli_command()
        .arg("-c")
        .arg(crate::repo::CLONE_REF_FORMAT)
        .arg("clone")
        .arg("--depth")
        .arg("1")
        .arg("--branch")
        .arg(branch)
        .arg(url)
        .arg(target_dir.to_string_lossy())
}

/// Keep fetching separate from reset so the installed version can be verified.
fn git_fetch_command(url: &str, branch: &str, target_dir: &Path, depth: &str) -> CommandSpec {
    git_cli_command()
        .arg("-C")
        .arg(target_dir.to_string_lossy())
        .arg("remote")
        .arg("set-url")
        .arg("origin")
        .arg(url)
        .after(
            git_cli_command()
                .arg("-C")
                .arg(target_dir.to_string_lossy())
                .arg("fetch")
                .arg("--depth")
                .arg(depth)
                .arg("origin")
                .arg(branch),
        )
}

fn git_reset_command(target_dir: &Path, verified_sha: &str) -> CommandSpec {
    git_cli_command()
        .arg("-C")
        .arg(target_dir.to_string_lossy())
        .arg("reset")
        .arg("--hard")
        .arg(verified_sha)
}

/// Handles the git cli command workflow.
fn git_cli_command() -> CommandSpec {
    let git = crate::repo::git_cli_executable().unwrap_or_else(|| Path::new("git"));
    CommandSpec::new(git)
        .arg("-c")
        .arg("credential.helper=")
        .arg("-c")
        .arg("credential.interactive=never")
        .arg("-c")
        .arg("core.askPass=echo")
        .arg("-c")
        .arg("core.sshCommand=ssh -o BatchMode=yes")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GCM_INTERACTIVE", "never")
        .env("GCM_MODAL_PROMPT", "0")
        .env("GIT_ASKPASS", "echo")
        .env("SSH_ASKPASS", "echo")
}

/// Handles the terminal finalize repos task workflow.
fn terminal_finalize_repos_task(
    output: ThreadOutput,
    cancelled: Arc<AtomicBool>,
    state: Arc<Mutex<TerminalWorkflowState>>,
) -> Result<(), String> {
    if cancelled.load(Ordering::Relaxed) {
        return Err("finalize task cancelled".to_string());
    }
    output.with_spinner(
        "repository finalize",
        "Repository state persisted",
        |spinner| {
            let mut state = state
                .lock()
                .map_err(|_| "terminal workflow state lock poisoned".to_string())?;
            let main_job = state
                .main_job
                .clone()
                .ok_or_else(|| "main repository job missing".to_string())?;
            let cpp_job = state
                .cpp_job
                .clone()
                .ok_or_else(|| "cpp repository job missing".to_string())?;
            let main_sha = state
                .main_outcome
                .as_ref()
                .map(|outcome| outcome.sha.clone())
                .ok_or_else(|| "main repository outcome missing".to_string())?;
            let cpp_sha = state
                .cpp_outcome
                .as_ref()
                .map(|outcome| outcome.sha.clone())
                .ok_or_else(|| "cpp repository outcome missing".to_string())?;
            let manager = state
                .manager
                .as_mut()
                .ok_or_else(|| "configuration manager missing".to_string())?;
            if !manager.config.general.no_update {
                spinner.set_detail("placing main repository files");
                finalize_job(&main_job).map_err(|error| error.message())?;
                spinner.set_detail("placing Cpp repository files");
                finalize_job(&cpp_job).map_err(|error| error.message())?;
            } else {
                spinner.set_detail("no_update enabled; keeping existing repository files");
            }
            spinner.set_detail("saving repository versions");
            if !manager.config.general.no_update {
                manager.config.general.current_baas_sha = main_sha;
                manager.config.general.current_baas_cpp_sha = cpp_sha;
            }
            manager.save().map_err(|error| error.message())?;
            copy_setup_to_install_root(manager).map_err(|error| error.message())?;
            Ok(())
        },
    )
}

/// Performs the copy setup to install root operation.
fn copy_setup_to_install_root(manager: &ConfigManager) -> UpdaterResult<()> {
    let root = manager.config.baas_root();
    if root.as_os_str().is_empty() {
        return Ok(());
    }

    let install_config = root.join("setup.toml");
    if manager.config_path == install_config {
        return Ok(());
    }

    fs::create_dir_all(&root)?;
    let content = toml::to_string_pretty(&manager.config)?;
    fs::write(install_config, content)?;
    Ok(())
}

/// Performs the run terminal environment prepare stage operation.
fn run_terminal_environment_prepare_stage(
    context: &TerminalStageContext<'_>,
    state: Arc<Mutex<TerminalWorkflowState>>,
) -> bool {
    let config = match terminal_config(&state) {
        Ok(config) => config,
        Err(error) => {
            let output = ThreadOutput {
                task_id: "environment".to_string(),
                region_id: "environment".to_string(),
                tx: context.renderer_tx.clone(),
            };
            output.line(OutputStyle::Error, &error);
            return false;
        }
    };
    let ranking_dir = match terminal_environment_ranking_dir(&state, &config) {
        Ok(path) => path,
        Err(error) => {
            let output = ThreadOutput {
                task_id: "environment-ranking".to_string(),
                region_id: "environment-ranking".to_string(),
                tx: context.renderer_tx.clone(),
            };
            output.line(OutputStyle::Error, &error);
            return false;
        }
    };
    if !uses_managed_runtime(&config) {
        for (task_id, message) in [
            (
                "uv-install",
                "Custom Python runtime configured; skipping UV install",
            ),
            (
                "cpython-source-ranking",
                "Custom Python runtime configured; skipping CPython source ranking",
            ),
            (
                "uv-python-install",
                "Custom Python runtime configured; skipping managed Python install",
            ),
            (
                "uv-venv",
                "Custom Python runtime configured; skipping managed virtual environment",
            ),
        ] {
            if !run_terminal_skip_task(context, task_id, message) {
                return false;
            }
        }
        return true;
    }

    let uv_spec = planned_thread_task(context.workflow_plan, "uv-install");
    if spawn_thread_task_with_outcome(
        context.inner,
        context.session_id,
        uv_spec,
        context.renderer_tx,
        context.completion_tx,
        (config.clone(), ranking_dir.clone()),
        terminal_uv_install_task,
    )
    .is_err()
        || !wait_for_task(context.completion_rx, "uv-install")
    {
        return false;
    }

    if managed_python_configured(&config) {
        return run_terminal_skip_task(
            context,
            "cpython-source-ranking",
            "Python virtual environment exists; skipping CPython source ranking",
        ) && run_terminal_skip_task(
            context,
            "uv-python-install",
            "Python virtual environment exists; skipping uv python install",
        ) && run_terminal_skip_task(
            context,
            "uv-venv",
            "Python virtual environment exists; skipping uv venv",
        );
    }

    let cpython_rank_spec = planned_thread_task(context.workflow_plan, "cpython-source-ranking");
    if spawn_thread_task(
        context.inner,
        context.session_id,
        cpython_rank_spec,
        context.renderer_tx,
        context.completion_tx,
        TerminalCpythonRankArgs {
            state: Arc::clone(&state),
            config: config.clone(),
            ranking_dir: ranking_dir.clone(),
            process: TerminalProcessContext::new(context),
        },
        terminal_cpython_rank_task,
    )
    .is_err()
        || !wait_for_task(context.completion_rx, "cpython-source-ranking")
    {
        return false;
    }

    let cpython_mirror = match terminal_cpython_source(&state) {
        Ok(source) => source,
        Err(error) => {
            let output = ThreadOutput {
                task_id: "cpython-source-ranking".to_string(),
                region_id: "cpython-source-ranking".to_string(),
                tx: context.renderer_tx.clone(),
            };
            output.line(OutputStyle::Error, &error);
            return false;
        }
    };

    if !run_terminal_skip_task(
        context,
        "uv-python-install",
        &format!("Python installed from {cpython_mirror}"),
    ) {
        return false;
    }

    if !managed_python_configured(&config)
        && !run_process_and_wait(
            context.inner,
            context.session_id,
            planned_direct_process_task(
                context.workflow_plan,
                "uv-venv",
                &uv_venv_command(&config),
            ),
            context.renderer_tx,
            context.completion_tx,
            context.completion_rx,
        )
    {
        return false;
    }

    true
}

/// Performs the run terminal dependency stage operation.
fn run_terminal_dependency_stage(
    context: &TerminalStageContext<'_>,
    state: Arc<Mutex<TerminalWorkflowState>>,
) -> bool {
    let config = match terminal_config(&state) {
        Ok(config) => config,
        Err(error) => {
            let output = ThreadOutput {
                task_id: "dependencies".to_string(),
                region_id: "dependencies".to_string(),
                tx: context.renderer_tx.clone(),
            };
            output.line(OutputStyle::Error, &error);
            return false;
        }
    };

    if !uses_managed_runtime(&config) {
        for (task_id, message) in [
            (
                "pypi-source-ranking",
                "Custom Python runtime configured; skipping PyPI source ranking",
            ),
            (
                "uv-compile",
                "Custom Python runtime configured; skipping dependency compilation",
            ),
            (
                "uv-sync",
                "Custom Python runtime configured; skipping dependency synchronization",
            ),
            (
                "uv-cache-clean",
                "Custom Python runtime configured; skipping UV cache cleanup",
            ),
        ] {
            if !run_terminal_skip_task(context, task_id, message) {
                return false;
            }
        }
        return true;
    }

    let requirements = match requirements_path(&config) {
        Some(path) => path,
        None => {
            let output = ThreadOutput {
                task_id: "uv-requirements".to_string(),
                region_id: "uv-requirements".to_string(),
                tx: context.renderer_tx.clone(),
            };
            output.line(OutputStyle::Error, "requirements file not found");
            return false;
        }
    };

    let ranking_dir = match terminal_environment_ranking_dir(&state, &config) {
        Ok(path) => path,
        Err(error) => {
            let output = ThreadOutput {
                task_id: "pypi-source-ranking".to_string(),
                region_id: "pypi-source-ranking".to_string(),
                tx: context.renderer_tx.clone(),
            };
            output.line(OutputStyle::Error, &error);
            return false;
        }
    };
    let pypi_rank_spec = planned_thread_task(context.workflow_plan, "pypi-source-ranking");
    if spawn_thread_task(
        context.inner,
        context.session_id,
        pypi_rank_spec,
        context.renderer_tx,
        context.completion_tx,
        TerminalPypiRankArgs {
            state: Arc::clone(&state),
            config: config.clone(),
            ranking_dir,
            process: TerminalProcessContext::new(context),
        },
        terminal_pypi_rank_task,
    )
    .is_err()
        || !wait_for_task(context.completion_rx, "pypi-source-ranking")
    {
        return false;
    }

    let pypi_index = match terminal_pypi_source(&state) {
        Ok(source) => source,
        Err(error) => {
            let output = ThreadOutput {
                task_id: "pypi-source-ranking".to_string(),
                region_id: "pypi-source-ranking".to_string(),
                tx: context.renderer_tx.clone(),
            };
            output.line(OutputStyle::Error, &error);
            return false;
        }
    };
    let dependencies_changed = state
        .lock()
        .ok()
        .and_then(|state| state.dependencies_changed)
        .unwrap_or(false);
    for (task_id, message) in [
        (
            "uv-compile",
            "uv compile completed during PyPI source failover",
        ),
        ("uv-sync", "uv sync completed during PyPI source failover"),
    ] {
        if !run_terminal_skip_task(context, task_id, message) {
            return false;
        }
    }
    if dependencies_changed && save_requirements_cache(&config, &requirements, &pypi_index).is_err()
    {
        return false;
    }
    if spawn_thread_task_with_outcome(
        context.inner,
        context.session_id,
        planned_thread_task(context.workflow_plan, "uv-cache-clean"),
        context.renderer_tx,
        context.completion_tx,
        TerminalUvCacheCleanArgs {
            config: config.clone(),
            process: TerminalProcessContext::new(context),
        },
        terminal_uv_cache_clean_task,
    )
    .is_err()
        || !wait_for_task(context.completion_rx, "uv-cache-clean")
    {
        return false;
    }

    true
}

fn run_terminal_legacy_migration(
    context: &TerminalStageContext<'_>,
    options: &WorkflowOptions,
    state: &Mutex<TerminalWorkflowState>,
    config: &UpdaterConfig,
) -> bool {
    let Some(snapshot) = options.legacy_migration_dir.clone() else {
        return true;
    };
    let cdk = match state.lock() {
        Ok(state) => state.private_mirrorc_cdk.clone().unwrap_or_default(),
        Err(_) => return false,
    };
    let root = config.baas_root();
    let credential_dir = options.mirrorc_credential_dir.clone();
    spawn_thread_task(
        context.inner,
        context.session_id,
        planned_thread_task(context.workflow_plan, "legacy-migration"),
        context.renderer_tx,
        context.completion_tx,
        (snapshot, root, credential_dir, cdk),
        |_, cancelled, (snapshot, root, credential_dir, cdk)| {
            if cancelled.load(Ordering::Relaxed) {
                return Err("Legacy migration cancelled".into());
            }
            let credential = credential_dir.as_deref().map(|dir| (dir, cdk.as_str()));
            legacy_ui::finish(&snapshot, &root, credential, &cancelled)
                .map_err(|error| error.message())
        },
    )
    .is_ok()
        && wait_for_task(context.completion_rx, "legacy-migration")
}

struct TerminalUvCacheCleanArgs {
    config: UpdaterConfig,
    process: TerminalProcessContext,
}

fn terminal_uv_cache_clean_task(
    output: ThreadOutput,
    cancelled: Arc<AtomicBool>,
    args: TerminalUvCacheCleanArgs,
) -> Result<ThreadTaskOutcome, String> {
    if cancelled.load(Ordering::Relaxed) {
        return Err("UV cache cleanup cancelled".to_string());
    }
    let cleaned = cleanup_uv_cache_after_sync(&args.config, &output, |command| {
        args.process.run(command, &output, &cancelled)
    })
    .map_err(|error| error.message())?;
    if cancelled.load(Ordering::Relaxed) {
        return Err("UV cache cleanup cancelled".to_string());
    }
    Ok(if cleaned {
        ThreadTaskOutcome::Success
    } else {
        ThreadTaskOutcome::Skipped
    })
}

/// Performs the run terminal skip task operation.
fn run_terminal_skip_task(
    context: &TerminalStageContext<'_>,
    task_id: &str,
    message: &str,
) -> bool {
    spawn_thread_task_with_outcome(
        context.inner,
        context.session_id,
        planned_thread_task(context.workflow_plan, task_id),
        context.renderer_tx,
        context.completion_tx,
        TerminalSkipArgs {
            message: message.to_string(),
        },
        terminal_skip_task,
    )
    .is_ok()
        && wait_for_task(context.completion_rx, task_id)
}

struct TerminalSkipArgs {
    message: String,
}

/// Handles the terminal skip task workflow.
fn terminal_skip_task(
    output: ThreadOutput,
    cancelled: Arc<AtomicBool>,
    args: TerminalSkipArgs,
) -> Result<ThreadTaskOutcome, String> {
    if cancelled.load(Ordering::Relaxed) {
        return Err("skip task cancelled".to_string());
    }
    output.line(OutputStyle::Muted, &args.message);
    Ok(ThreadTaskOutcome::Skipped)
}

/// Performs the run terminal launch stage operation.
fn run_terminal_launch_stage(
    context: &TerminalStageContext<'_>,
    config: UpdaterConfig,
    launch: bool,
    pipe_name: Option<&str>,
    shm_name: Option<&str>,
) -> bool {
    if !launch || !config.general.launch {
        return run_terminal_skip_task(
            context,
            "launch-backend",
            "Backend launch disabled; skipping backend launch",
        );
    }
    if shm_name.is_some()
        && let Err(error) = validate_backend_shm_support(&config)
    {
        // Report a failed launch task immediately instead of leaving the
        // frontend on the connection screen until its port timeout expires.
        if spawn_thread_task(
            context.inner,
            context.session_id,
            planned_thread_task(context.workflow_plan, "launch-backend"),
            context.renderer_tx,
            context.completion_tx,
            error.message(),
            |_output, _cancel, message| Err(message),
        )
        .is_ok()
        {
            let _ = wait_for_task(context.completion_rx, "launch-backend");
        }
        return false;
    }
    let report_launch_failure = |error: UpdaterError| {
        if spawn_thread_task(
            context.inner,
            context.session_id,
            planned_thread_task(context.workflow_plan, "launch-backend"),
            context.renderer_tx,
            context.completion_tx,
            error.message(),
            |_output, _cancel, message| Err(message),
        )
        .is_ok()
        {
            let _ = wait_for_task(context.completion_rx, "launch-backend");
        }
        false
    };
    let port = match available_port() {
        Ok(port) => port,
        Err(error) => return report_launch_failure(error),
    };
    let command = match (shm_name, pipe_name) {
        (Some(name), _) => launch_backend_shm_command(&config, port, name),
        (None, Some(name)) => launch_backend_pipe_command(&config, port, name),
        (None, None) => launch_backend_command(&config, port),
    };
    let spec = planned_direct_process_task(context.workflow_plan, "launch-backend", &command);
    let inner = Arc::clone(context.inner);
    let session_id = context.session_id.to_string();
    if spawn_thread_task(
        context.inner,
        context.session_id,
        spec,
        context.renderer_tx,
        context.completion_tx,
        (command, port, inner, session_id),
        |output, cancelled, (command, port, inner, session_id)| {
            if cancelled.load(Ordering::Relaxed) || !session_is_current(&inner, &session_id) {
                return Err(UpdaterError::Cancelled.message());
            }
            let mut backend = SpawnedBackend::spawn(
                &command,
                &output.task_id,
                &output.region_id,
                Some(&output.tx),
            )?;
            let pid = backend.pid();
            output.write(&format!("Detached process started with pid {pid}\r\n"));
            let result = wait_for_backend_ready_with_hooks(
                &mut backend,
                port,
                BACKEND_READY_TIMEOUT,
                || cancelled.load(Ordering::Relaxed) || !session_is_current(&inner, &session_id),
                backend_auth_endpoint_ready,
                Some(BACKEND_READY_SLOW_HINT_AFTER),
                || {
                    output.line(
                        OutputStyle::Muted,
                        &format!(
                            "Backend (pid {pid}) is still starting; first launch or high system load may take a few minutes..."
                        ),
                    );
                },
            );
            match result {
                Ok(()) => {
                    if cancelled.load(Ordering::Relaxed) || !session_is_current(&inner, &session_id)
                    {
                        backend.terminate();
                        return Err(UpdaterError::Cancelled.message());
                    }
                    backend.detach();
                    Ok(())
                }
                Err(error) => {
                    backend.terminate();
                    Err(error.message())
                }
            }
        },
    )
    .is_err()
    {
        return false;
    }
    if !wait_for_task(context.completion_rx, "launch-backend")
        || !session_is_current(context.inner, context.session_id)
    {
        return false;
    }
    let _ = context.renderer_tx.send(RendererEvent::BackendReady {
        base_backend_addr: "127.0.0.1".to_string(),
        base_backend_port: port,
    });
    true
}

/// Handles the terminal uv install task workflow.
fn terminal_uv_install_task(
    output: ThreadOutput,
    cancelled: Arc<AtomicBool>,
    (config, ranking_dir): (UpdaterConfig, PathBuf),
) -> Result<ThreadTaskOutcome, String> {
    if cancelled.load(Ordering::Relaxed) {
        return Err("uv install task cancelled".to_string());
    }
    if uv_executable(&config).exists() {
        output.line(
            OutputStyle::Muted,
            "uv is already installed; skipping UV install",
        );
        return Ok(ThreadTaskOutcome::Skipped);
    }
    with_environment_source_failover(
        EnvironmentSourceKind::Uv,
        &config,
        Some(&ranking_dir),
        &HttpSourceProbe,
        &output,
        |url| ensure_uv_installed_from(&config, url, &ReqwestDownloader, &output),
    )
    .map(|_| ThreadTaskOutcome::Success)
    .map_err(|error| error.message())
}

struct TerminalCpythonRankArgs {
    state: Arc<Mutex<TerminalWorkflowState>>,
    config: UpdaterConfig,
    ranking_dir: PathBuf,
    process: TerminalProcessContext,
}

/// Handles the terminal cpython rank task workflow.
fn terminal_cpython_rank_task(
    output: ThreadOutput,
    cancelled: Arc<AtomicBool>,
    args: TerminalCpythonRankArgs,
) -> Result<(), String> {
    if cancelled.load(Ordering::Relaxed) {
        return Err("cpython source ranking task cancelled".to_string());
    }
    let (cpython_mirror, ()) = with_environment_source_failover(
        EnvironmentSourceKind::Cpython,
        &args.config,
        Some(&args.ranking_dir),
        &HttpSourceProbe,
        &output,
        |url| {
            with_cpython_install_mirror(
                url,
                &ReqwestDownloader,
                &output,
                &|| cancelled.load(Ordering::Relaxed),
                |mirror| {
                    args.process.run(
                        &uv_python_install_command_with_mirror(&args.config, mirror),
                        &output,
                        &cancelled,
                    )
                },
            )
        },
    )
    .map_err(|error| error.message())?;
    let mut state = args
        .state
        .lock()
        .map_err(|_| "terminal workflow state lock poisoned".to_string())?;
    state.cpython_mirror = Some(cpython_mirror);
    output.line(
        OutputStyle::Success,
        "CPython installed from selected source",
    );
    Ok(())
}

struct TerminalPypiRankArgs {
    state: Arc<Mutex<TerminalWorkflowState>>,
    config: UpdaterConfig,
    ranking_dir: PathBuf,
    process: TerminalProcessContext,
}

/// Handles the terminal pypi rank task workflow.
fn terminal_pypi_rank_task(
    output: ThreadOutput,
    cancelled: Arc<AtomicBool>,
    args: TerminalPypiRankArgs,
) -> Result<(), String> {
    if cancelled.load(Ordering::Relaxed) {
        return Err("pypi source ranking task cancelled".to_string());
    }
    let requirements =
        requirements_path(&args.config).ok_or_else(|| "requirements file not found".to_string())?;
    crate::environ::check_appimage_python(&args.config, |check| {
        args.process.run(check, &output, &cancelled)
    })
    .map_err(|error| error.message())?;
    let (pypi_index, dependencies_changed) = with_environment_source_failover(
        EnvironmentSourceKind::Pypi,
        &args.config,
        Some(&args.ranking_dir),
        &HttpSourceProbe,
        &output,
        |url| {
            if requirements_compile_cached(&args.config, &requirements, url)? {
                return Ok(false);
            }
            args.process.run(
                &uv_compile_command_with_index(&args.config, &requirements, url),
                &output,
                &cancelled,
            )?;
            args.process.run(
                &uv_sync_command_with_index(&args.config, url),
                &output,
                &cancelled,
            )?;
            Ok(true)
        },
    )
    .map_err(|error| error.message())?;
    crate::environ::check_appimage_dependencies(&args.config, &output, |check| {
        args.process.run(check, &output, &cancelled)
    })
    .map_err(|error| error.message())?;
    let mut state = args
        .state
        .lock()
        .map_err(|_| "terminal workflow state lock poisoned".to_string())?;
    state.pypi_index = Some(pypi_index);
    state.dependencies_changed = Some(dependencies_changed);
    output.line(
        OutputStyle::Success,
        if dependencies_changed {
            "Dependencies synchronized from selected PyPI source"
        } else {
            "Requirements unchanged for persisted PyPI source"
        },
    );
    Ok(())
}

/// Detached backend child process tracked until readiness succeeds or fails.
///
/// Holding [`Child`] keeps the OS process handle / unreaped PID owned by this
/// process until [`Self::detach`] hands it off to a background reaper thread or
/// [`Self::terminate`] (or [`Drop`]) stops and reaps it.
pub struct SpawnedBackend {
    child: Option<Child>,
    pid: u32,
    #[cfg(unix)]
    isolated_pgid: Option<u32>,
    pid_file: Option<PathBuf>,
}

impl SpawnedBackend {
    /// Spawns a detached backend command, starts draining its pipes, and
    /// writes its PID file when configured.
    pub fn spawn(
        command: &CommandSpec,
        task_id: &str,
        region_id: &str,
        renderer_tx: Option<&Sender<RendererEvent>>,
    ) -> Result<Self, String> {
        let mut process = Command::new(&command.program);
        baas_term::processor::configure_host_command(&mut process);
        process
            .args(&command.args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        if let Some(cwd) = &command.cwd {
            process.current_dir(cwd);
        }
        for (key, value) in &command.env {
            process.env(key, value);
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            process.creation_flags(0x08000000);
        }
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            process.process_group(0);
        }

        let mut child = process.spawn().map_err(|error| error.to_string())?;
        let pid = child.id();
        capture_detached_process_output(&mut child, task_id, region_id, renderer_tx);

        let mut spawned = Self {
            child: Some(child),
            pid,
            #[cfg(unix)]
            isolated_pgid: Some(pid),
            pid_file: None,
        };
        if let Some(pid_file) = &command.detached_pid_file {
            if let Err(error) = write_pid_file(pid_file, pid) {
                spawned.terminate();
                return Err(error);
            }
            spawned.pid_file = Some(pid_file.clone());
        }
        Ok(spawned)
    }

    /// Returns the OS process identifier of the spawned backend.
    pub fn pid(&self) -> u32 {
        self.pid
    }

    /// Returns the exit status if the spawned backend has already exited.
    pub fn check_exited(&mut self) -> Option<ExitStatus> {
        let status = match self.child.as_mut()?.try_wait() {
            Ok(Some(status)) => status,
            Ok(None) | Err(_) => return None,
        };
        self.child = None;
        self.remove_pid_file_if_owned();
        Some(status)
    }

    /// Hands the running backend off to a background reaper thread so it
    /// outlives startup without becoming a zombie when it exits later.
    pub fn detach(mut self) {
        self.pid_file = None;
        if let Some(mut child) = self.child.take() {
            thread::spawn(move || {
                let _ = child.wait();
            });
        }
    }

    /// Terminates the spawned backend process (and its process tree / Unix
    /// process group) if it is still running, removing the PID file only when
    /// it still points to this PID.
    pub fn terminate(&mut self) {
        let Some(mut child) = self.child.take() else {
            return;
        };
        #[cfg(unix)]
        let isolated_pgid = self.isolated_pgid.take();
        #[cfg(not(unix))]
        let isolated_pgid: Option<u32> = None;

        let exited = terminate_spawned_child(&mut child, self.pid, isolated_pgid);
        if exited {
            self.remove_pid_file_if_owned();
        } else {
            // Keep the PID file on disk so later stop/update guards still see
            // the live process, while reaping the handle if it exits later.
            self.pid_file = None;
            thread::spawn(move || {
                let _ = child.wait();
            });
        }
    }

    fn remove_pid_file_if_owned(&mut self) {
        let Some(pid_file) = self.pid_file.take() else {
            return;
        };
        let Ok(text) = fs::read_to_string(&pid_file) else {
            return;
        };
        if text
            .split_whitespace()
            .next()
            .and_then(|token| token.parse::<u32>().ok())
            == Some(self.pid)
        {
            let _ = fs::remove_file(&pid_file);
        }
    }
}

impl Drop for SpawnedBackend {
    fn drop(&mut self) {
        self.terminate();
    }
}

fn write_pid_file(path: &Path, pid: u32) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    fs::write(path, pid.to_string()).map_err(|error| error.to_string())
}

#[cfg(any(unix, test))]
fn should_signal_process_group(
    pid: u32,
    target_pgid: Option<u32>,
    caller_pgid: Option<u32>,
) -> bool {
    match (target_pgid, caller_pgid) {
        (Some(pgid), Some(caller)) => pgid == pid && pgid != caller,
        _ => false,
    }
}

#[cfg(unix)]
fn process_group_id(pid: u32) -> Option<u32> {
    let output = Command::new("ps")
        .args(["-p", &pid.to_string(), "-o", "pgid="])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    String::from_utf8_lossy(&output.stdout)
        .trim()
        .parse::<u32>()
        .ok()
}

#[cfg(unix)]
fn process_group_has_live_members(pgid: u32) -> bool {
    let Ok(output) = Command::new("ps")
        .args(["-A", "-o", "pgid=,stat="])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
    else {
        return false;
    };
    if !output.status.success() {
        return false;
    }
    String::from_utf8_lossy(&output.stdout).lines().any(|line| {
        let mut parts = line.split_whitespace();
        let Some(entry_pgid) = parts.next().and_then(|value| value.parse::<u32>().ok()) else {
            return false;
        };
        let Some(stat) = parts.next() else {
            return false;
        };
        entry_pgid == pgid && !stat.starts_with('Z')
    })
}

#[cfg(unix)]
fn send_unix_signal(signal: &str, target: &str) {
    let _ = Command::new("kill")
        .args([signal, "--", target])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

#[cfg(unix)]
fn wait_for_child_and_group_exit(
    child: &mut Child,
    child_exited: &mut bool,
    pgid_target: Option<u32>,
    budget: Duration,
) -> bool {
    let started = Instant::now();
    loop {
        if !*child_exited && matches!(child.try_wait(), Ok(Some(_))) {
            *child_exited = true;
        }
        let group_gone = pgid_target.is_none_or(|pgid| !process_group_has_live_members(pgid));
        if *child_exited && group_gone {
            return true;
        }
        if started.elapsed() >= budget {
            return false;
        }
        thread::sleep(BACKEND_TERMINATE_POLL_INTERVAL);
    }
}

fn terminate_spawned_child(child: &mut Child, pid: u32, isolated_pgid: Option<u32>) -> bool {
    #[cfg(windows)]
    {
        let _ = isolated_pgid;
        if matches!(child.try_wait(), Ok(Some(_))) {
            return true;
        }
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x08000000;
        let _ = Command::new("taskkill.exe")
            .args(["/PID", &pid.to_string(), "/T", "/F"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW)
            .status();
        if wait_for_child_exit(child, BACKEND_TERMINATE_GRACE_BUDGET) {
            return true;
        }
        let _ = child.kill();
        wait_for_child_exit(child, BACKEND_TERMINATE_FORCE_BUDGET)
    }
    #[cfg(unix)]
    {
        let caller_pgid = process_group_id(std::process::id());
        // Keep the Child handle unreaped until we verify the group so the OS
        // cannot recycle `pid` before we decide whether to signal `-pgid`.
        let observed_pgid = process_group_id(pid).or(isolated_pgid);
        let pgid_target = should_signal_process_group(pid, observed_pgid, caller_pgid)
            .then_some(pid)
            .filter(|_| isolated_pgid == Some(pid));

        let mut child_exited = matches!(child.try_wait(), Ok(Some(_)));
        let group_has_members = pgid_target.is_some_and(process_group_has_live_members);
        if child_exited && !group_has_members {
            return true;
        }

        if let Some(pgid) = pgid_target {
            send_unix_signal("-TERM", &format!("-{pgid}"));
        }
        if !child_exited {
            send_unix_signal("-TERM", &pid.to_string());
        }
        if wait_for_child_and_group_exit(
            child,
            &mut child_exited,
            pgid_target,
            BACKEND_TERMINATE_GRACE_BUDGET,
        ) {
            return true;
        }

        if let Some(pgid) = pgid_target {
            send_unix_signal("-KILL", &format!("-{pgid}"));
        }
        if !child_exited {
            let _ = child.kill();
        }
        let _ = wait_for_child_and_group_exit(
            child,
            &mut child_exited,
            pgid_target,
            BACKEND_TERMINATE_FORCE_BUDGET,
        );
        child_exited
    }
}

#[cfg(windows)]
fn wait_for_child_exit(child: &mut Child, budget: Duration) -> bool {
    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => return true,
            Ok(None) if started.elapsed() < budget => {
                thread::sleep(BACKEND_TERMINATE_POLL_INTERVAL);
            }
            _ => return false,
        }
    }
}

/// Waits until the spawned backend's HTTP `/auth/remember` endpoint responds,
/// failing fast if the child exits early or the caller cancels.
pub fn wait_for_backend_ready<F>(
    backend: &mut SpawnedBackend,
    port: u16,
    timeout: Duration,
    is_cancelled: F,
) -> UpdaterResult<()>
where
    F: FnMut() -> bool,
{
    wait_for_backend_ready_with_hooks(
        backend,
        port,
        timeout,
        is_cancelled,
        backend_auth_endpoint_ready,
        None,
        || {},
    )
}

#[cfg(test)]
fn wait_for_backend_ready_with_probe<F, P>(
    backend: &mut SpawnedBackend,
    port: u16,
    timeout: Duration,
    is_cancelled: F,
    probe: P,
) -> UpdaterResult<()>
where
    F: FnMut() -> bool,
    P: FnMut(u16) -> bool,
{
    wait_for_backend_ready_with_hooks(backend, port, timeout, is_cancelled, probe, None, || {})
}

fn wait_for_backend_ready_with_hooks<F, P, H>(
    backend: &mut SpawnedBackend,
    port: u16,
    timeout: Duration,
    mut is_cancelled: F,
    mut probe: P,
    slow_hint_after: Option<Duration>,
    mut on_slow_start: H,
) -> UpdaterResult<()>
where
    F: FnMut() -> bool,
    P: FnMut(u16) -> bool,
    H: FnMut(),
{
    let started = Instant::now();
    let mut slow_hint_emitted = false;
    loop {
        if is_cancelled() {
            return Err(UpdaterError::Cancelled);
        }
        if let Some(status) = backend.check_exited() {
            return Err(UpdaterError::Workflow(format_backend_early_exit(
                port, status,
            )));
        }
        if probe(port) {
            if is_cancelled() {
                return Err(UpdaterError::Cancelled);
            }
            if let Some(status) = backend.check_exited() {
                return Err(UpdaterError::Workflow(format_backend_early_exit(
                    port, status,
                )));
            }
            return Ok(());
        }
        let elapsed = started.elapsed();
        if elapsed >= timeout {
            return Err(UpdaterError::Workflow(format!(
                "backend auth endpoint did not become ready on 127.0.0.1:{port} within {}",
                format_ready_timeout(timeout)
            )));
        }
        if !slow_hint_emitted
            && let Some(threshold) = slow_hint_after
            && elapsed >= threshold
        {
            slow_hint_emitted = true;
            on_slow_start();
        }
        let remaining = timeout.saturating_sub(elapsed);
        thread::sleep(remaining.min(BACKEND_READY_POLL_INTERVAL));
    }
}

fn format_ready_timeout(timeout: Duration) -> String {
    if timeout >= Duration::from_secs(1) && timeout.subsec_millis() == 0 {
        format!("{}s", timeout.as_secs())
    } else {
        format!("{}ms", timeout.as_millis())
    }
}

fn format_backend_early_exit(port: u16, status: ExitStatus) -> String {
    if let Some(code) = status.code() {
        return format!(
            "backend process exited before becoming ready on 127.0.0.1:{port} (exit code {code})"
        );
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        if let Some(signal) = status.signal() {
            return format!(
                "backend process exited before becoming ready on 127.0.0.1:{port} (signal {signal})"
            );
        }
    }
    format!("backend process exited before becoming ready on 127.0.0.1:{port} ({status})")
}

/// Handles the backend auth endpoint ready workflow.
fn backend_auth_endpoint_ready(port: u16) -> bool {
    // A refused loopback connect can otherwise stall for ~1 second on Windows.
    let address = std::net::SocketAddr::from(([127, 0, 0, 1], port));
    let Ok(mut stream) = TcpStream::connect_timeout(&address, Duration::from_millis(20)) else {
        return false;
    };
    let timeout = Some(Duration::from_millis(700));
    let _ = stream.set_read_timeout(timeout);
    let _ = stream.set_write_timeout(timeout);
    if stream
        .write_all(b"GET /auth/remember HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n")
        .is_err()
    {
        return false;
    }
    let mut response = [0_u8; 16];
    stream
        .read(&mut response)
        .map(|read| read > 0 && response.starts_with(b"HTTP/"))
        .unwrap_or(false)
}

/// Handles the terminal config workflow.
fn terminal_config(state: &Arc<Mutex<TerminalWorkflowState>>) -> Result<UpdaterConfig, String> {
    let state = state
        .lock()
        .map_err(|_| "terminal workflow state lock poisoned".to_string())?;
    state
        .manager
        .as_ref()
        .map(|manager| manager.config.clone())
        .ok_or_else(|| "configuration not initialized".to_string())
}

/// Handles the terminal cpython source workflow.
fn terminal_cpython_source(state: &Arc<Mutex<TerminalWorkflowState>>) -> Result<String, String> {
    let state = state
        .lock()
        .map_err(|_| "terminal workflow state lock poisoned".to_string())?;
    state
        .cpython_mirror
        .clone()
        .ok_or_else(|| "CPython mirror not ranked".to_string())
}

/// Handles the terminal pypi source workflow.
fn terminal_pypi_source(state: &Arc<Mutex<TerminalWorkflowState>>) -> Result<String, String> {
    let state = state
        .lock()
        .map_err(|_| "terminal workflow state lock poisoned".to_string())?;
    state
        .pypi_index
        .clone()
        .ok_or_else(|| "PyPI index not ranked".to_string())
}

/// Handles the terminal environment ranking dir workflow.
fn terminal_environment_ranking_dir(
    state: &Arc<Mutex<TerminalWorkflowState>>,
    config: &UpdaterConfig,
) -> Result<PathBuf, String> {
    let state = state
        .lock()
        .map_err(|_| "terminal workflow state lock poisoned".to_string())?;
    Ok(state
        .ranking_dir
        .clone()
        .unwrap_or_else(|| environment_ranking_dir(config)))
}

/// Performs the wait for task operation.
fn wait_for_task(completion_rx: &mpsc::Receiver<TaskCompletion>, task_id: &str) -> bool {
    baas_term::common::wait_for_completion(completion_rx, task_id)
        .map(|completion| completion.success)
        .unwrap_or(false)
}

/// Handles the finish terminal session workflow.
fn finish_terminal_session(
    inner: &Arc<Mutex<TermState>>,
    session_id: &str,
    renderer_tx: &Sender<RendererEvent>,
    success: bool,
) {
    if session_is_current(inner, session_id) {
        let _ = renderer_tx.send(RendererEvent::SessionFinished { success });
    }
}

/// Handles the fail terminal session workflow.
fn fail_terminal_session(
    inner: &Arc<Mutex<TermState>>,
    session_id: &str,
    renderer_tx: &Sender<RendererEvent>,
    cleanup_state: &Arc<Mutex<WorkflowCleanupState>>,
) {
    let _ = cleanup_workflow_state(cleanup_state);
    finish_terminal_session(inner, session_id, renderer_tx, false);
}

/// Handles the direct script workflow.
fn direct_script(command: &CommandSpec) -> ScriptCommand {
    let program = command.program.to_string_lossy().to_string();
    let display = std::iter::once(program.as_str())
        .chain(command.args.iter().map(String::as_str))
        .collect::<Vec<_>>()
        .join(" ");

    ScriptCommand {
        program: program.to_string(),
        args: command.args.clone(),
        display,
        cwd: command
            .cwd
            .as_ref()
            .map(|cwd| cwd.to_string_lossy().to_string())
            .unwrap_or_else(|| ".".to_string()),
        env: command.env.clone(),
        detached: command.detached,
        detached_pid_file: command
            .detached_pid_file
            .as_ref()
            .map(|path| path.to_string_lossy().to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::NoopOutput;
    use baas_term::types::TaskHandle;

    fn terminal_process_fixture() -> (
        TerminalProcessContext,
        ThreadOutput,
        Arc<AtomicBool>,
        mpsc::Receiver<RendererEvent>,
    ) {
        let (tx, rx) = mpsc::channel();
        let cancelled = Arc::new(AtomicBool::new(false));
        let mut state = TermState {
            current_session_id: Some("uv-test".to_string()),
            rows: 32,
            cols: 120,
            ..TermState::default()
        };
        state.tasks.insert(
            "pypi-source-ranking".to_string(),
            Arc::new(TaskHandle::Thread {
                cancel: Arc::clone(&cancelled),
            }),
        );
        let context = TerminalProcessContext {
            inner: Arc::new(Mutex::new(state)),
            session_id: "uv-test".to_string(),
            renderer_tx: tx.clone(),
            workflow_plan: terminal_workflow_plan(),
        };
        let output = ThreadOutput {
            task_id: "pypi-source-ranking".to_string(),
            region_id: "pypi-source-ranking".to_string(),
            tx,
        };
        (context, output, cancelled, rx)
    }

    #[cfg(windows)]
    fn gated_terminal_command(root: &Path, exit_code: i32) -> CommandSpec {
        let script = root.join("child.ps1");
        fs::write(&script, format!(
            "[Console]::Out.Write(\"uv-live-out`nuv-live-progress`r\"); [Console]::Out.Flush(); [Console]::Error.Write(\"uv-live-err`n\"); [Console]::Error.Flush(); $until = [DateTime]::UtcNow.AddSeconds(20); while (!(Test-Path -LiteralPath $env:BAAS_TERM_TEST_GATE) -and [DateTime]::UtcNow -lt $until) {{ Start-Sleep -Milliseconds 20 }}; exit {exit_code}"
        )).unwrap();
        CommandSpec::new("powershell.exe")
            .arg("-NoLogo")
            .arg("-NoProfile")
            .arg("-NonInteractive")
            .arg("-File")
            .arg(script.to_string_lossy())
            .env(
                "BAAS_TERM_TEST_GATE",
                root.join("release").to_string_lossy(),
            )
            .cwd(root)
    }

    #[cfg(not(windows))]
    fn gated_terminal_command(root: &Path, exit_code: i32) -> CommandSpec {
        let script = root.join("child.sh");
        fs::write(&script, format!(
            "printf 'uv-live-out\\nuv-live-progress\\r'; printf 'uv-live-err\\n' >&2; count=0; while [ ! -f \"$BAAS_TERM_TEST_GATE\" ] && [ $count -lt 1000 ]; do sleep 0.02; count=$((count+1)); done; exit {exit_code}"
        )).unwrap();
        CommandSpec::new("/bin/sh")
            .arg(script.to_string_lossy())
            .env(
                "BAAS_TERM_TEST_GATE",
                root.join("release").to_string_lossy(),
            )
            .cwd(root)
    }

    fn receive_live_child_output(rx: &mpsc::Receiver<RendererEvent>) -> String {
        let deadline = Instant::now() + Duration::from_secs(15);
        let mut text = String::new();
        while Instant::now() < deadline {
            if let Ok(RendererEvent::Output {
                task_id,
                region_id,
                chunk,
            }) = rx.recv_timeout(Duration::from_millis(100))
            {
                assert_eq!(task_id, "pypi-source-ranking");
                assert_eq!(region_id, "pypi-source-ranking");
                text.push_str(&String::from_utf8_lossy(&chunk));
                if text.contains("uv-live-out") && text.contains("uv-live-err") {
                    return text;
                }
            }
        }
        panic!("PTY did not deliver live stdout and stderr: {text:?}");
    }

    #[test]
    fn terminal_environment_pty_streams_before_exit_and_preserves_failure() {
        let root = tempfile::tempdir().unwrap();
        let command = gated_terminal_command(root.path(), 7);
        let (context, output, cancelled, rx) = terminal_process_fixture();
        let child_context = context.clone();
        let child_cancelled = Arc::clone(&cancelled);
        let worker = thread::spawn(move || child_context.run(&command, &output, &child_cancelled));
        let text = receive_live_child_output(&rx);
        assert!(
            text.contains('\r'),
            "carriage-return output was lost: {text:?}"
        );
        assert!(
            !worker.is_finished(),
            "output must arrive while the child is alive"
        );
        {
            let state = context.inner.lock().unwrap();
            assert!(
                matches!(state.tasks["pypi-source-ranking"].as_ref(), TaskHandle::Thread { cancel } if Arc::ptr_eq(cancel, &cancelled))
            );
            assert!(
                state
                    .tasks
                    .values()
                    .any(|handle| matches!(handle.as_ref(), TaskHandle::Process { .. }))
            );
        }
        fs::write(root.path().join("release"), "continue").unwrap();
        let error = worker.join().unwrap().unwrap_err();
        assert!(error.message().contains("7"), "exit code lost: {error}");
        assert_eq!(context.inner.lock().unwrap().tasks.len(), 1);
        assert!(!cancelled.load(Ordering::Relaxed));
    }

    #[test]
    fn terminal_environment_pty_abort_cancels_child_and_preserves_new_session() {
        let root = tempfile::tempdir().unwrap();
        let command = gated_terminal_command(root.path(), 0);
        let (context, _output, _cancelled, rx) = terminal_process_fixture();
        let child_context = context.clone();
        let (completion_tx, completion_rx) = mpsc::channel();
        let (result_tx, result_rx) = mpsc::channel();
        spawn_thread_task(
            &context.inner,
            &context.session_id,
            planned_thread_task(&context.workflow_plan, "pypi-source-ranking"),
            &context.renderer_tx,
            &completion_tx,
            (),
            move |output, cancelled, ()| {
                let result = child_context.run(&command, &output, &cancelled);
                result_tx.send(result.clone()).unwrap();
                result.map_err(|error| error.message())
            },
        )
        .unwrap();
        receive_live_child_output(&rx);
        let cancelled = {
            let state = context.inner.lock().unwrap();
            match state.tasks["pypi-source-ranking"].as_ref() {
                TaskHandle::Thread { cancel } => Arc::clone(cancel),
                _ => panic!("parent thread handle was replaced"),
            }
        };
        let handles = {
            let mut state = context.inner.lock().unwrap();
            state.current_session_id = None;
            state
                .tasks
                .drain()
                .map(|(_, handle)| handle)
                .collect::<Vec<_>>()
        };
        assert_eq!(handles.len(), 2, "abort must own both parent and child");
        for handle in handles {
            match handle.as_ref() {
                TaskHandle::Thread { cancel } => cancel.store(true, Ordering::Relaxed),
                TaskHandle::Process { child, .. } => {
                    child.lock().unwrap().kill().unwrap();
                }
            }
        }
        let new_handle = Arc::new(TaskHandle::Thread {
            cancel: Arc::new(AtomicBool::new(false)),
        });
        {
            let mut state = context.inner.lock().unwrap();
            state.current_session_id = Some("new-session".to_string());
            state
                .tasks
                .insert("pypi-source-ranking".to_string(), Arc::clone(&new_handle));
        }
        let completion = completion_rx.recv_timeout(Duration::from_secs(10)).unwrap();
        assert!(!completion.success);
        assert_eq!(
            result_rx.recv_timeout(Duration::from_secs(1)).unwrap(),
            Err(UpdaterError::Cancelled)
        );
        assert!(cancelled.load(Ordering::Relaxed));
        let state = context.inner.lock().unwrap();
        assert_eq!(state.tasks.len(), 1);
        assert!(Arc::ptr_eq(
            &state.tasks["pypi-source-ranking"],
            &new_handle
        ));
    }

    /// Opt-in integration fixture uses an existing UV/Python and a generated
    /// local wheel. Offline/no-index prevents every package network request.
    #[test]
    #[ignore = "set BAAS_TEST_UV and BAAS_TEST_PYTHON to existing local executables"]
    fn terminal_environment_pty_uv_compiles_and_syncs_offline_wheel() {
        let uv = PathBuf::from(std::env::var_os("BAAS_TEST_UV").expect("BAAS_TEST_UV"));
        let python = std::env::var("BAAS_TEST_PYTHON").expect("BAAS_TEST_PYTHON");
        let root = tempfile::tempdir().unwrap();
        let wheels = root.path().join("wheels");
        fs::create_dir(&wheels).unwrap();
        let wheel =
            fs::File::create(wheels.join("baas_pty_fixture-0.0.1-py3-none-any.whl")).unwrap();
        let mut zip = zip::ZipWriter::new(wheel);
        for (path, content) in [
            ("baas_pty_fixture.py", "value = 1\n"),
            (
                "baas_pty_fixture-0.0.1.dist-info/METADATA",
                "Metadata-Version: 2.1\nName: baas-pty-fixture\nVersion: 0.0.1\n",
            ),
            (
                "baas_pty_fixture-0.0.1.dist-info/WHEEL",
                "Wheel-Version: 1.0\nGenerator: baas-pty-test\nRoot-Is-Purelib: true\nTag: py3-none-any\n",
            ),
            (
                "baas_pty_fixture-0.0.1.dist-info/RECORD",
                "baas_pty_fixture.py,,\nbaas_pty_fixture-0.0.1.dist-info/METADATA,,\nbaas_pty_fixture-0.0.1.dist-info/WHEEL,,\nbaas_pty_fixture-0.0.1.dist-info/RECORD,,\n",
            ),
        ] {
            zip.start_file(path, zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(content.as_bytes()).unwrap();
        }
        zip.finish().unwrap();
        let mut config = UpdaterConfig::default();
        config.paths.baas_root_path = root.path().to_string_lossy().to_string();
        let requirements = root.path().join("requirements.txt");
        fs::write(&requirements, "baas-pty-fixture==0.0.1\n").unwrap();
        let (context, output, cancelled, rx) = terminal_process_fixture();
        context
            .run(
                &CommandSpec::new(&uv)
                    .arg("venv")
                    .arg(root.path().join(".venv").to_string_lossy())
                    .arg("--python")
                    .arg(python)
                    .arg("--no-python-downloads")
                    .arg("--offline")
                    .env("UV_CACHE_DIR", root.path().join("cache").to_string_lossy())
                    .cwd(root.path()),
                &output,
                &cancelled,
            )
            .unwrap();
        for mut command in [
            uv_compile_command_with_index(&config, &requirements, "https://unused.invalid/simple"),
            uv_sync_command_with_index(&config, "https://unused.invalid/simple"),
        ] {
            command.program = uv.clone();
            command
                .env
                .push(("UV_LINK_MODE".to_string(), "symlink".to_string()));
            command.args.extend([
                "--offline".to_string(),
                "--no-index".to_string(),
                "--find-links".to_string(),
                wheels.to_string_lossy().to_string(),
            ]);
            context.run(&command, &output, &cancelled).unwrap();
        }
        let text = rx
            .try_iter()
            .filter_map(|event| match event {
                RendererEvent::Output { chunk, .. } => {
                    Some(String::from_utf8_lossy(&chunk).into_owned())
                }
                _ => None,
            })
            .collect::<String>();
        assert!(
            text.contains("Resolved"),
            "compile output missing: {text:?}"
        );
        assert!(text.contains("Installed"), "sync output missing: {text:?}");
        assert!(
            text.contains("baas-pty-fixture"),
            "package output missing: {text:?}"
        );
        assert!(
            fs::read_to_string(root.path().join("requirements.service.lock"))
                .unwrap()
                .contains("baas-pty-fixture==0.0.1")
        );
        assert!(
            !requirements_compile_cached(&config, &requirements, "https://unused.invalid/simple")
                .unwrap()
        );
        save_requirements_cache(&config, &requirements, "https://unused.invalid/simple").unwrap();
        assert!(
            requirements_compile_cached(&config, &requirements, "https://unused.invalid/simple")
                .unwrap()
        );
        let user_config = root.path().join("config/account.json");
        fs::create_dir_all(user_config.parent().unwrap()).unwrap();
        fs::write(&user_config, "preserve user configuration").unwrap();
        let shared_cache = tempfile::tempdir().unwrap();
        let shared_marker = shared_cache.path().join("unrelated-wheel");
        fs::write(&shared_marker, "preserve unrelated cache").unwrap();
        assert!(
            cleanup_uv_cache_after_sync(&config, &output, |command| {
                let mut command = command.clone();
                command.program = uv.clone();
                command.env.push((
                    "UV_CACHE_DIR".to_string(),
                    shared_cache.path().to_string_lossy().into_owned(),
                ));
                context.run(&command, &output, &cancelled)
            })
            .unwrap()
        );
        context
            .run(
                &CommandSpec::new(crate::environ::venv_python(&config))
                    .arg("-c")
                    .arg("import baas_pty_fixture; assert baas_pty_fixture.value == 1")
                    .cwd(root.path()),
                &output,
                &cancelled,
            )
            .unwrap();
        assert_eq!(
            fs::read_to_string(user_config).unwrap(),
            "preserve user configuration"
        );
        assert_eq!(
            fs::read_to_string(shared_marker).unwrap(),
            "preserve unrelated cache"
        );
        assert_eq!(context.inner.lock().unwrap().tasks.len(), 1);
    }

    #[test]
    fn dot_installation_uses_setup_parent_after_relocation() {
        let dir = tempfile::tempdir().unwrap();
        for name in ["first", "relocated"] {
            let root = dir.path().join(name);
            fs::create_dir_all(&root).unwrap();
            let setup = root.join("setup.toml");
            fs::write(&setup, "[paths]\nbaas_root_path = '.'\n").unwrap();
            for install_path in [None, Some(PathBuf::from("."))] {
                let manager = load_manager(&WorkflowOptions {
                    config_path: Some(setup.clone()),
                    install_path,
                    ..Default::default()
                })
                .unwrap();
                assert_eq!(manager.config.baas_root(), root);
                assert_eq!(manager.config.tmp_dir(), root.join("tmp"));
                assert_eq!(
                    crate::environ::backend_pid_path(&manager.config),
                    root.join(".baas-updater/backend.pid")
                );
            }
        }
    }

    #[test]
    fn abort_cleans_only_owned_staging_in_a_shared_tmp_directory() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("main-repo");
        fs::create_dir_all(root.join("config")).unwrap();
        fs::write(root.join("config/profile"), "keep").unwrap();
        fs::create_dir_all(dir.path().join("cpp-repo")).unwrap();
        let mut config = UpdaterConfig::default();
        config.paths.baas_root_path = root.to_string_lossy().into_owned();
        config.paths.tmp_path = dir.path().to_string_lossy().into_owned();
        let mut cleanup = WorkflowCleanupState::default();
        for kind in [RepositoryKind::Main, RepositoryKind::Cpp] {
            let job = repository_job(&config, kind, &mut cleanup).unwrap();
            fs::create_dir_all(&job.target_dir).unwrap();
            fs::write(job.target_dir.join("partial.pack"), "partial").unwrap();
        }
        let removed = cleanup.cleanup().unwrap();
        assert_eq!(removed.len(), 1);
        assert!(!removed[0].exists());
        fs::create_dir(&removed[0]).unwrap();
        assert!(cleanup.cleanup().unwrap().is_empty());
        assert!(removed[0].exists());
        assert_eq!(
            fs::read_to_string(root.join("config/profile")).unwrap(),
            "keep"
        );
        assert!(dir.path().join("cpp-repo").exists());
    }

    #[test]
    fn gitless_upgrade_merges_code_and_restarts_at_the_same_revision() {
        if !RealGitExecutor.has_cli() {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("BAAS Tauri");
        let source = dir.path().join("upstream");
        let repo = git2::Repository::init(&source).unwrap();
        repo.set_head("refs/heads/master").unwrap();
        let mut index = repo.index().unwrap();
        for file in [
            "core/managed.py",
            "main.service.py",
            "config/profile",
            ".app_storage.json",
            "setup.toml",
        ] {
            let path = source.join(file);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, "new").unwrap();
            index.add_path(Path::new(file)).unwrap();
        }
        let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
        let sig = git2::Signature::now("offline test", "test@example.invalid").unwrap();
        let sha = repo
            .commit(Some("HEAD"), &sig, &sig, "test", &tree, &[])
            .unwrap();
        let url = source.to_string_lossy().replace('\\', "/");
        let preserved = [
            "config/profile",
            ".app_storage.json",
            "setup.toml",
            ".venv/pyvenv.cfg",
            ".baas-updater/state",
            "core/local.py",
            "core/ocr/baas_ocr_client/bin/local",
            "user.txt",
        ];
        for file in preserved {
            let path = root.join(file);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, "keep").unwrap();
        }
        fs::write(root.join("core/managed.py"), "old").unwrap();
        let mut config = UpdaterConfig::default();
        config.paths.baas_root_path = root.to_string_lossy().into_owned();
        let manager = RepoManager::new(RealGitExecutor);
        for expected in [UpdateStatus::Installed, UpdateStatus::Skipped] {
            let mut cleanup = WorkflowCleanupState::default();
            let job = repository_job(&config, RepositoryKind::Main, &mut cleanup).unwrap();
            assert_eq!(job.needs_move, expected == UpdateStatus::Installed);
            let result = manager
                .sync_from(
                    &RepoSyncOptions {
                        kind: RepositoryKind::Main,
                        channel: config.general.channel,
                        target_dir: job.target_dir.clone(),
                        ranking_path: None,
                        git_backend: GitBackend::GitCli,
                        expected_sha: Some(sha),
                    },
                    &url,
                    &NoopOutput,
                )
                .unwrap();
            assert_eq!(result.status, expected);
            finalize_job(&job).unwrap();
            cleanup.cleanup().unwrap();
            assert_eq!(
                RealGitExecutor.local_sha_git2(&root).unwrap(),
                sha.to_string()
            );
            assert_eq!(
                fs::read_to_string(root.join("core/managed.py")).unwrap(),
                "new"
            );
            for file in preserved {
                assert_eq!(
                    fs::read_to_string(root.join(file)).unwrap(),
                    "keep",
                    "{file}"
                );
            }
        }
    }

    #[test]
    fn conflicting_directory_is_not_replaced_by_a_staged_file() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("installed");
        let stage = dir.path().join("staged");
        fs::create_dir_all(root.join("custom")).unwrap();
        fs::write(root.join("custom/notes"), "keep").unwrap();
        git2::Repository::init(&stage).unwrap();
        fs::write(stage.join("custom"), "file").unwrap();
        let job = RepositoryJob {
            target_dir: stage,
            final_dir: root.clone(),
            needs_move: true,
        };
        assert!(finalize_job(&job).is_err());
        assert!(!root.join(".git").exists());
        assert_eq!(
            fs::read_to_string(root.join("custom/notes")).unwrap(),
            "keep"
        );
    }

    /// Handles the git cpp job reclones when existing bin has no git metadata workflow.
    #[test]
    fn git_cpp_job_reclones_when_existing_bin_has_no_git_metadata() {
        let dir = tempfile::tempdir().unwrap();
        let install_path = dir.path().join("BAAS");
        let bin_dir = install_path
            .join("core")
            .join("ocr")
            .join("baas_ocr_client")
            .join("bin");
        fs::create_dir_all(&bin_dir).unwrap();
        fs::write(bin_dir.join("mirror-file.txt"), "from mirror").unwrap();

        let mut config = UpdaterConfig::default();
        config.paths.baas_root_path = install_path.to_string_lossy().to_string();

        let mut cleanup = WorkflowCleanupState::default();
        let job = repository_job(&config, RepositoryKind::Cpp, &mut cleanup).unwrap();

        assert!(job.needs_move);
        assert!(job.target_dir.starts_with(install_path.join("tmp")));
        assert!(job.target_dir.ends_with("cpp-repo"));
        assert_eq!(job.final_dir, bin_dir);
    }

    /// Handles the mirrorc jobs use final dirs without requiring git metadata workflow.
    #[test]
    fn mirrorc_uses_stable_main_and_git_staging_for_ocr_and_dev() {
        let dir = tempfile::tempdir().unwrap();
        let install_path = dir.path().join("BAAS");
        let mut config = UpdaterConfig::default();
        config.paths.baas_root_path = install_path.to_string_lossy().to_string();
        config.general.mirrorc_cdk = "cdk".to_string();

        let mut cleanup = WorkflowCleanupState::default();
        let main_job = repository_job(&config, RepositoryKind::Main, &mut cleanup).unwrap();
        let cpp_job = repository_job(&config, RepositoryKind::Cpp, &mut cleanup).unwrap();

        assert!(!main_job.needs_move);
        assert_eq!(main_job.target_dir, install_path);
        assert!(cpp_job.needs_move);
        assert!(cpp_job.target_dir.starts_with(install_path.join("tmp")));
        assert!(cpp_job.target_dir.ends_with("cpp-repo"));
        config.general.channel = crate::UpdateChannel::Dev;
        assert!(
            repository_job(&config, RepositoryKind::Main, &mut cleanup)
                .unwrap()
                .needs_move
        );
        assert_ne!(
            configured_repository_source(&config, RepositoryKind::Main),
            BackendSource::MirrorChyan
        );
    }

    #[test]
    fn checked_git_workflow_does_not_switch_to_a_paid_source() {
        let workspace = tempfile::tempdir().unwrap();
        let root = workspace.path().join("installed");
        let setup = workspace.path().join("setup.toml");
        let private = workspace.path().join("native");
        mirrorc_credentials::store(&private, "fixture-only").unwrap();
        let checked = serde_json::from_value(serde_json::json!({
            "mode": "checked",
            "channel": "stable",
            "version": "checked",
            "source": "github",
        }))
        .unwrap();
        let state = Arc::new(Mutex::new(TerminalWorkflowState::default()));
        let (_, output, cancelled, _rx) = terminal_process_fixture();
        terminal_config_task(
            output,
            cancelled,
            TerminalConfigArgs {
                options: WorkflowOptions {
                    config_path: Some(setup),
                    install_path: Some(root),
                    mirrorc_credential_dir: Some(private),
                    backend_update: checked,
                    ..WorkflowOptions::default()
                },
                state: Arc::clone(&state),
                cleanup_state: new_workflow_cleanup_state(),
            },
        )
        .unwrap();
        assert_eq!(
            state.lock().unwrap().backend_update,
            BackendUpdateMode::Resume
        );
    }

    #[test]
    fn migration_passes_the_legacy_cdk_to_the_repository_installer() {
        let workspace = tempfile::tempdir().unwrap();
        let root = workspace.path().join("legacy-install");
        let snapshot = workspace.path().join("snapshot");
        fs::create_dir_all(&root).unwrap();
        fs::create_dir_all(snapshot.join("config")).unwrap();
        fs::write(
            snapshot.join("baas.preference.json"),
            serde_json::json!({"installPath": root, "mirrorcCdk": "fixture-only"}).to_string(),
        )
        .unwrap();
        let setup = root.join("setup.toml");
        ConfigManager::load_from(&setup)
            .unwrap()
            .update(|config| {
                config.general.channel = crate::UpdateChannel::Dev;
                config.general.no_update = true;
            })
            .unwrap();
        let state = Arc::new(Mutex::new(TerminalWorkflowState::default()));
        let (tx, _rx) = mpsc::channel();
        terminal_config_task(
            ThreadOutput {
                task_id: "updater-config".into(),
                region_id: "updater-config".into(),
                tx,
            },
            Arc::new(AtomicBool::new(false)),
            TerminalConfigArgs {
                options: WorkflowOptions {
                    config_path: Some(setup),
                    install_path: Some(root.clone()),
                    legacy_migration_dir: Some(snapshot),
                    ..WorkflowOptions::default()
                },
                state: Arc::clone(&state),
                cleanup_state: new_workflow_cleanup_state(),
            },
        )
        .unwrap();
        let state = state.lock().unwrap();
        let general = &state.manager.as_ref().unwrap().config.general;
        assert_eq!(state.private_mirrorc_cdk.as_deref(), Some("fixture-only"));
        assert_eq!(general.channel, crate::UpdateChannel::Stable);
        assert!(!general.no_update);
        assert!(general.mirrorc_cdk.is_empty());
        let job = state.main_job.as_ref().unwrap();
        assert_eq!(job.target_dir, root);
        assert!(!job.needs_move);
    }

    /// Handles the mirrorc cleanup removes extra git metadata workflow.
    #[test]
    fn mirrorc_cleanup_removes_extra_git_metadata() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("repo");
        let git_dir = target.join(".git");
        fs::create_dir_all(&git_dir).unwrap();
        fs::write(git_dir.join("HEAD"), "ref: refs/heads/master").unwrap();

        remove_git_metadata_if_present(&target, &NoopOutput).unwrap();

        assert!(!git_dir.exists());
    }

    /// Handles the terminal workflow plan models parallel update and dependency order workflow.
    #[test]
    fn terminal_workflow_plan_models_parallel_update_and_dependency_order() {
        let plan = terminal_workflow_plan();
        let main = plan.node("main-repository").unwrap();
        let cpp = plan.node("cpp-repository").unwrap();
        let uv = plan.node("uv-install").unwrap();
        let cpython = plan.node("cpython-source-ranking").unwrap();
        let python = plan.node("uv-python-install").unwrap();
        let venv = plan.node("uv-venv").unwrap();
        let git_record = plan.node("git-record-sha").unwrap();
        let finalize = plan.node("updater-finalize-repos").unwrap();
        let compile = plan.node("uv-compile").unwrap();
        let launch = plan.node("launch-backend").unwrap();

        assert_eq!(main.stage, cpp.stage);
        assert_eq!(main.stage, uv.stage);
        assert_eq!(cpython.stage, uv.stage + 1);
        assert_eq!(python.stage, cpython.stage + 1);
        assert_eq!(venv.stage, python.stage + 1);
        assert!(git_record.stage > main.stage);
        assert!(finalize.stage > git_record.stage);
        assert!(finalize.stage > venv.stage);
        assert!(compile.stage > finalize.stage);
        assert!(
            plan.edges
                .iter()
                .any(|edge| edge.from == "uv-install" && edge.to == "cpython-source-ranking")
        );
        assert!(
            plan.edges
                .iter()
                .any(|edge| edge.from == "git-record-sha" && edge.to == "updater-finalize-repos")
        );
        assert_eq!(plan.nodes.len() as u8, compile.step_total);
        assert!(launch.running_region_unlimited);
        assert_eq!(launch.running_region_max_lines, None);
    }

    #[test]
    fn migration_restores_profiles_after_install_and_before_launch() {
        assert!(terminal_workflow_plan().node("legacy-migration").is_none());
        let plan = terminal_workflow_plan_with_migration(true);
        let cleanup = plan.node("uv-cache-clean").unwrap();
        let migration = plan.node("legacy-migration").unwrap();
        let launch = plan.node("launch-backend").unwrap();
        assert!(cleanup.stage < migration.stage);
        assert!(migration.stage < launch.stage);
    }

    #[test]
    fn terminal_git_reset_reports_the_real_index_lock() {
        if !RealGitExecutor.has_cli() {
            return;
        }
        let fixture = tempfile::tempdir().unwrap();
        let source = fixture.path().join("source");
        let target = fixture.path().join("installed");
        fs::create_dir(&source).unwrap();
        let git = |path: &Path, args: &[&str]| {
            let result = std::process::Command::new("git")
                .args(["-c", "user.name=Updater test", "-c", "user.email=test@example.invalid"])
                .args(args)
                .current_dir(path)
                .output()
                .unwrap();
            assert!(result.status.success(), "{args:?}: {}", String::from_utf8_lossy(&result.stderr));
        };
        git(&source, &["init", "-b", "master"]);
        fs::write(source.join("revision"), "v1").unwrap();
        git(&source, &["add", "revision"]);
        git(&source, &["commit", "-m", "v1"]);
        let url = source.to_string_lossy().replace('\\', "/");
        RealGitExecutor.clone_cli(&url, "master", &target).unwrap();
        fs::write(source.join("revision"), "v2").unwrap();
        git(&source, &["add", "revision"]);
        git(&source, &["commit", "-m", "v2"]);

        let index_lock = target.join(".git/index.lock");
        fs::write(&index_lock, "existing operation").unwrap();
        let (context, output, cancelled, _rx) = terminal_process_fixture();
        let args = TerminalRepoArgs {
            kind: RepositoryKind::Main,
            state: Arc::new(Mutex::new(TerminalWorkflowState::default())),
            git_backend_override: None,
            inner: context.inner,
            session_id: context.session_id,
            renderer_tx: context.renderer_tx,
            workflow_plan: context.workflow_plan,
        };
        let git = TerminalGitExecutor { args: &args, output: &output, cancelled: &cancelled };
        let error = git.update_cli(&url, "master", &target, None).unwrap_err();
        assert_eq!(error.code(), "local", "{error}");
        assert!(error.message().contains("index.lock"), "{error}");
        assert_eq!(fs::read_to_string(&index_lock).unwrap(), "existing operation");
        assert_eq!(fs::read_to_string(target.join("revision")).unwrap(), "v1");

        fs::remove_file(index_lock).unwrap();
        git.update_cli(&url, "master", &target, None).unwrap();
        assert_eq!(fs::read_to_string(target.join("revision")).unwrap(), "v2");
    }

    #[test]
    fn git_fetch_command_keeps_reset_separate_for_validation() {
        let command = git_fetch_command(
            "https://example.invalid/repo.git",
            "master",
            Path::new("repo"),
            "64",
        );
        let sequence = command.command_sequence();
        assert_eq!(sequence.len(), 2);
        assert!(
            sequence[1]
                .args
                .ends_with(&["fetch", "--depth", "64", "origin", "master"].map(str::to_string))
        );
        assert!(
            sequence
                .iter()
                .all(|command| !command.args.iter().any(|arg| arg == "reset"))
        );
        let reset = git_reset_command(Path::new("repo"), "verified-commit");
        assert!(
            reset
                .args
                .ends_with(&["reset", "--hard", "verified-commit"].map(str::to_string))
        );
    }

    #[test]
    fn backend_ready_probe_requires_http_response() {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let handle = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = [0_u8; 128];
            let _ = stream.read(&mut request).unwrap();
            stream
                .write_all(b"HTTP/1.1 405 Method Not Allowed\r\nContent-Length: 0\r\n\r\n")
                .unwrap();
        });

        assert!(backend_auth_endpoint_ready(port));
        handle.join().unwrap();
    }

    #[test]
    fn backend_ready_probe_rejects_non_http_listener() {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let handle = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = [0_u8; 128];
            let _ = stream.read(&mut request);
            stream.write_all(b"not an HTTP server").unwrap();
        });
        assert!(!backend_auth_endpoint_ready(port));
        handle.join().unwrap();
    }

    #[test]
    fn refused_backend_probe_has_bounded_connect_time() {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        drop(listener);
        let started = Instant::now();
        assert!(!backend_auth_endpoint_ready(port));
        assert!(started.elapsed() < Duration::from_millis(500));
    }

    #[cfg(windows)]
    fn long_running_backend_command(pid_file: &Path) -> CommandSpec {
        CommandSpec::new("cmd.exe")
            .arg("/c")
            .arg("ping -n 30 127.0.0.1 >nul")
            .detached()
            .detached_pid_file(pid_file)
    }

    #[cfg(not(windows))]
    fn long_running_backend_command(pid_file: &Path) -> CommandSpec {
        CommandSpec::new("/bin/sh")
            .arg("-c")
            .arg("exec sleep 30")
            .detached()
            .detached_pid_file(pid_file)
    }

    #[cfg(windows)]
    fn exiting_backend_command(pid_file: &Path, exit_code: i32) -> CommandSpec {
        CommandSpec::new("cmd.exe")
            .arg("/c")
            .arg(format!("exit {exit_code}"))
            .detached()
            .detached_pid_file(pid_file)
    }

    #[cfg(not(windows))]
    fn exiting_backend_command(pid_file: &Path, exit_code: i32) -> CommandSpec {
        CommandSpec::new("/bin/sh")
            .arg("-c")
            .arg(format!("exit {exit_code}"))
            .detached()
            .detached_pid_file(pid_file)
    }

    #[test]
    fn backend_ready_timeout_covers_cold_start() {
        assert!(BACKEND_READY_TIMEOUT >= Duration::from_secs(300));
        assert_eq!(format_ready_timeout(BACKEND_READY_TIMEOUT), "300s");
        assert_eq!(format_ready_timeout(Duration::from_millis(120)), "120ms");
    }

    #[test]
    fn backend_ready_wait_emits_slow_start_hint_once() {
        let dir = tempfile::tempdir().unwrap();
        let pid_file = dir.path().join("backend.pid");
        let mut backend = SpawnedBackend::spawn(
            &long_running_backend_command(&pid_file),
            "launch-backend",
            "launch-backend",
            None,
        )
        .unwrap();

        // Keep two unsuccessful polls past the hint threshold, even when a
        // busy runner deschedules the test between polls.
        let mut hints = 0_u32;
        let mut polls = 0_u32;
        wait_for_backend_ready_with_hooks(
            &mut backend,
            51359,
            Duration::from_secs(5),
            || false,
            |_| {
                polls += 1;
                polls == 3
            },
            Some(Duration::ZERO),
            || hints += 1,
        )
        .unwrap();

        assert_eq!(polls, 3);
        assert_eq!(hints, 1);
        backend.terminate();
        assert!(!pid_file.exists());
    }

    #[test]
    fn backend_ready_wait_succeeds_after_delayed_http_startup() {
        let dir = tempfile::tempdir().unwrap();
        let pid_file = dir.path().join("backend.pid");
        let mut backend = SpawnedBackend::spawn(
            &long_running_backend_command(&pid_file),
            "launch-backend",
            "launch-backend",
            None,
        )
        .unwrap();
        assert_eq!(
            fs::read_to_string(&pid_file).unwrap().trim(),
            backend.pid().to_string()
        );

        let mut polls = 0_u32;
        wait_for_backend_ready_with_probe(
            &mut backend,
            51359,
            Duration::from_secs(5),
            || false,
            |_| {
                polls += 1;
                polls >= 3
            },
        )
        .unwrap();
        assert_eq!(polls, 3);

        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = [0_u8; 128];
            let _ = stream.read(&mut request);
            stream
                .write_all(b"HTTP/1.1 405 Method Not Allowed\r\nContent-Length: 0\r\n\r\n")
                .unwrap();
        });

        wait_for_backend_ready(&mut backend, port, Duration::from_secs(5), || false).unwrap();
        server.join().unwrap();
        backend.terminate();
        assert!(!pid_file.exists());
    }

    #[test]
    fn backend_ready_wait_fails_fast_when_child_exits_early() {
        let dir = tempfile::tempdir().unwrap();
        let pid_file = dir.path().join("backend.pid");
        let mut backend = SpawnedBackend::spawn(
            &exiting_backend_command(&pid_file, 7),
            "launch-backend",
            "launch-backend",
            None,
        )
        .unwrap();

        let started = Instant::now();
        let error = wait_for_backend_ready_with_probe(
            &mut backend,
            51359,
            Duration::from_secs(30),
            || false,
            |_| false,
        )
        .unwrap_err();

        assert!(
            started.elapsed() < Duration::from_secs(5),
            "early exit should not stall until readiness timeout"
        );
        assert_eq!(error.code(), "workflow");
        assert!(
            error
                .message()
                .contains("exited before becoming ready on 127.0.0.1:51359"),
            "{error}"
        );
        assert!(error.message().contains("exit code 7"), "{error}");
        assert!(!pid_file.exists(), "stale pid file should be cleaned up");
    }

    #[test]
    fn backend_ready_wait_timeout_terminates_child_and_removes_pid_file() {
        let dir = tempfile::tempdir().unwrap();
        let pid_file = dir.path().join("backend.pid");
        let mut backend = SpawnedBackend::spawn(
            &long_running_backend_command(&pid_file),
            "launch-backend",
            "launch-backend",
            None,
        )
        .unwrap();
        let pid = backend.pid();

        let error = wait_for_backend_ready_with_probe(
            &mut backend,
            51359,
            Duration::from_millis(120),
            || false,
            |_| false,
        )
        .unwrap_err();

        assert_eq!(error.code(), "workflow");
        assert!(
            error
                .message()
                .contains("backend auth endpoint did not become ready on 127.0.0.1:51359 within 120ms"),
            "{error}"
        );
        assert!(pid_file.exists());
        drop(backend);
        assert!(!pid_file.exists());

        #[cfg(not(windows))]
        {
            let alive = Command::new("kill")
                .args(["-0", &pid.to_string()])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .map(|status| status.success())
                .unwrap_or(false);
            assert!(!alive, "timed-out backend pid {pid} should be terminated");
        }
        #[cfg(windows)]
        let _ = pid;
    }

    #[test]
    fn backend_ready_wait_cancellation_stops_promptly_and_cleans_up() {
        let dir = tempfile::tempdir().unwrap();
        let pid_file = dir.path().join("backend.pid");
        let mut backend = SpawnedBackend::spawn(
            &long_running_backend_command(&pid_file),
            "launch-backend",
            "launch-backend",
            None,
        )
        .unwrap();

        let cancelled = Arc::new(AtomicBool::new(false));
        let probe_cancelled = Arc::clone(&cancelled);
        let mut attempts = 0_u32;
        let started = Instant::now();
        let error = wait_for_backend_ready_with_probe(
            &mut backend,
            51359,
            Duration::from_secs(30),
            || cancelled.load(Ordering::Relaxed),
            |_| {
                attempts += 1;
                if attempts >= 2 {
                    probe_cancelled.store(true, Ordering::Relaxed);
                    // Even if the probe returns true as cancellation arrives,
                    // cancellation must win instead of reporting ready.
                    return true;
                }
                false
            },
        )
        .unwrap_err();

        assert_eq!(error, UpdaterError::Cancelled);
        assert!(started.elapsed() < Duration::from_secs(5));
        drop(backend);
        assert!(!pid_file.exists());
    }

    #[test]
    fn spawned_backend_terminate_preserves_replaced_pid_file() {
        let dir = tempfile::tempdir().unwrap();
        let pid_file = dir.path().join("backend.pid");
        let mut backend = SpawnedBackend::spawn(
            &long_running_backend_command(&pid_file),
            "launch-backend",
            "launch-backend",
            None,
        )
        .unwrap();
        let replacement = backend.pid().wrapping_add(1).max(1).to_string();
        fs::write(&pid_file, &replacement).unwrap();

        backend.terminate();

        assert_eq!(fs::read_to_string(&pid_file).unwrap(), replacement);
    }

    #[test]
    fn spawned_backend_detach_preserves_pid_file() {
        let dir = tempfile::tempdir().unwrap();
        let pid_file = dir.path().join("backend.pid");
        let backend = SpawnedBackend::spawn(
            &exiting_backend_command(&pid_file, 0),
            "launch-backend",
            "launch-backend",
            None,
        )
        .unwrap();
        let expected = backend.pid().to_string();

        backend.detach();

        assert_eq!(fs::read_to_string(&pid_file).unwrap().trim(), expected);
    }

    #[cfg(not(windows))]
    #[test]
    fn spawned_backend_terminate_force_kills_unresponsive_child() {
        let dir = tempfile::tempdir().unwrap();
        let pid_file = dir.path().join("backend.pid");
        let (tx, rx) = mpsc::channel();
        let command = CommandSpec::new("/bin/sh")
            .arg("-c")
            .arg("trap '' TERM; printf 'ready\\n'; while true; do sleep 1; done")
            .detached()
            .detached_pid_file(&pid_file);
        let mut backend =
            SpawnedBackend::spawn(&command, "launch-backend", "launch-backend", Some(&tx)).unwrap();
        let pid = backend.pid();

        let deadline = Instant::now() + Duration::from_secs(5);
        let mut output = String::new();
        while Instant::now() < deadline {
            if let Ok(RendererEvent::Output { chunk, .. }) = rx.recv_timeout(Duration::from_millis(50))
            {
                output.push_str(&String::from_utf8_lossy(&chunk));
                if output.contains("ready") {
                    break;
                }
            }
        }
        assert!(output.contains("ready"), "child did not install TERM trap: {output:?}");

        backend.terminate();
        assert!(!pid_file.exists());
        let alive = Command::new("kill")
            .args(["-0", &pid.to_string()])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|status| status.success())
            .unwrap_or(false);
        assert!(!alive, "unresponsive backend pid {pid} should be force-killed");
    }

    #[test]
    fn process_group_signal_guard_never_targets_caller_or_unisolated_group() {
        assert!(should_signal_process_group(2000, Some(2000), Some(1000)));
        assert!(!should_signal_process_group(2000, Some(1000), Some(1000)));
        assert!(!should_signal_process_group(2000, Some(2000), Some(2000)));
        assert!(!should_signal_process_group(2000, Some(1999), Some(1000)));
        assert!(!should_signal_process_group(2000, None, Some(1000)));
        assert!(!should_signal_process_group(2000, Some(2000), None));
    }

    #[cfg(unix)]
    #[test]
    fn spawned_backend_terminate_reaps_grandchild_processes() {
        let dir = tempfile::tempdir().unwrap();
        let pid_file = dir.path().join("backend.pid");
        let (tx, rx) = mpsc::channel();
        // Parent exits immediately on TERM while grandchild ignores TERM, proving
        // terminate() isolates the process group and escalates to SIGKILL on -pgid.
        let command = CommandSpec::new("/bin/sh")
            .arg("-c")
            .arg(
                "sh -c \"trap '' TERM; while true; do sleep 1; done\" & \
                 gc=$!; \
                 trap 'exit 0' TERM; \
                 printf 'grandchild=%s\\n' \"$gc\"; \
                 while true; do sleep 1; done",
            )
            .detached()
            .detached_pid_file(&pid_file);
        let mut backend =
            SpawnedBackend::spawn(&command, "launch-backend", "launch-backend", Some(&tx)).unwrap();
        let pid = backend.pid();

        let deadline = Instant::now() + Duration::from_secs(5);
        let mut output = String::new();
        let mut grandchild_pid: Option<u32> = None;
        while Instant::now() < deadline && grandchild_pid.is_none() {
            if let Ok(RendererEvent::Output { chunk, .. }) =
                rx.recv_timeout(Duration::from_millis(50))
            {
                output.push_str(&String::from_utf8_lossy(&chunk));
                grandchild_pid = output.lines().find_map(|line| {
                    line.trim()
                        .strip_prefix("grandchild=")
                        .and_then(|value| value.parse::<u32>().ok())
                });
            }
        }
        let grandchild_pid =
            grandchild_pid.unwrap_or_else(|| panic!("grandchild pid was not reported: {output:?}"));
        let caller_pgid = process_group_id(std::process::id()).unwrap();
        assert_eq!(process_group_id(pid), Some(pid));
        assert_ne!(pid, caller_pgid);
        assert_eq!(process_group_id(grandchild_pid), Some(pid));

        backend.terminate();

        let grandchild_alive = Command::new("kill")
            .args(["-0", &grandchild_pid.to_string()])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|status| status.success())
            .unwrap_or(false);
        if grandchild_alive {
            let _ = Command::new("kill")
                .args(["-KILL", &grandchild_pid.to_string()])
                .status();
        }
        assert!(
            !grandchild_alive,
            "grandchild pid {grandchild_pid} in backend pgid {pid} survived terminate()"
        );
        assert!(!pid_file.exists());
    }
}
