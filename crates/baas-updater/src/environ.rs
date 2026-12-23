//! UV and Python environment setup.

use crate::{
    OutputSink, OutputStyle, UpdaterError, UpdaterResult,
    config::UpdaterConfig,
    constants::{
        CPYTHON_GITCODE_MIRROR, CPYTHON_HEAD, CPYTHON_MACOS_ARM64_MIRRORS, PYPI_SOURCE_LIST,
        UV_SRC_HEAD,
    },
    repo::{
        SourceProbe, SourceRanking, SourceSelector, benchmark_source_probes_with_output,
        benchmark_sources_with_output, save_ranking,
    },
};
use flate2::read::GzDecoder;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    fs,
    io::{Cursor, Read},
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, Instant},
};
use tar::Archive;
use zip::ZipArchive;

/// Process command specification used by the environment module.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommandSpec {
    /// Program executable.
    pub program: PathBuf,
    /// Program arguments.
    pub args: Vec<String>,
    /// Working directory.
    pub cwd: Option<PathBuf>,
    /// Environment overrides.
    pub env: Vec<(String, String)>,
    /// Whether the process should be spawned and detached instead of waited on.
    pub detached: bool,
    /// Optional pid file written when a detached process starts.
    pub detached_pid_file: Option<PathBuf>,
    /// Additional commands executed serially after this command succeeds.
    pub after: Vec<CommandSpec>,
}

impl CommandSpec {
    /// Creates a new command specification.
    pub fn new(program: impl Into<PathBuf>) -> Self {
        Self {
            program: program.into(),
            args: Vec::new(),
            cwd: None,
            env: Vec::new(),
            detached: false,
            detached_pid_file: None,
            after: Vec::new(),
        }
    }

    /// Appends one argument.
    pub fn arg(mut self, arg: impl Into<String>) -> Self {
        self.args.push(arg.into());
        self
    }

    /// Appends one environment variable.
    pub fn env(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.env.push((key.into(), value.into()));
        self
    }

    /// Sets the working directory.
    pub fn cwd(mut self, cwd: impl Into<PathBuf>) -> Self {
        self.cwd = Some(cwd.into());
        self
    }

    /// Marks this command as detached.
    pub fn detached(mut self) -> Self {
        self.detached = true;
        self
    }

    /// Sets the pid file written after a detached process starts.
    pub fn detached_pid_file(mut self, path: impl Into<PathBuf>) -> Self {
        self.detached_pid_file = Some(path.into());
        self
    }

    /// Appends a command to run after this command succeeds.
    pub fn after(mut self, command: CommandSpec) -> Self {
        self.after.push(command);
        self
    }

    /// Returns this command followed by all appended commands as a flat sequence.
    pub fn command_sequence(&self) -> Vec<CommandSpec> {
        let mut primary = self.clone();
        let after = std::mem::take(&mut primary.after);
        let mut commands = vec![primary];
        for command in after {
            commands.extend(command.command_sequence());
        }
        commands
    }
}

/// Runs process commands for environment setup.
pub trait ProcessRunner {
    /// Runs a command and returns an error when it fails.
    fn run<O: OutputSink + ?Sized>(&self, command: &CommandSpec, output: &O) -> UpdaterResult<()>;
}

/// Downloads binary assets.
pub trait AssetDownloader {
    /// Downloads bytes from a URL.
    fn download<O: OutputSink + ?Sized>(&self, url: &str, output: &O) -> UpdaterResult<Vec<u8>>;

    /// Downloads an asset while respecting cancellation when supported.
    fn download_with_cancellation<O: OutputSink + ?Sized>(
        &self,
        url: &str,
        output: &O,
        cancelled: &dyn Fn() -> bool,
        max_bytes: usize,
    ) -> UpdaterResult<Vec<u8>> {
        if cancelled() {
            return Err(UpdaterError::Cancelled);
        }
        let bytes = self.download(url, output)?;
        if cancelled() {
            return Err(UpdaterError::Cancelled);
        }
        if bytes.len() > max_bytes {
            return Err(UpdaterError::Network(
                "download exceeds size limit".to_string(),
            ));
        }
        Ok(bytes)
    }
}

/// Real process runner using `std::process::Command`.
#[derive(Debug, Clone, Copy, Default)]
pub struct RealProcessRunner;

impl ProcessRunner for RealProcessRunner {
    /// Performs the run operation.
    fn run<O: OutputSink + ?Sized>(&self, command: &CommandSpec, output: &O) -> UpdaterResult<()> {
        for command in command.command_sequence() {
            self.run_single(&command, output)?;
        }
        Ok(())
    }
}

impl RealProcessRunner {
    /// Performs the run single operation.
    fn run_single<O: OutputSink + ?Sized>(
        &self,
        command: &CommandSpec,
        output: &O,
    ) -> UpdaterResult<()> {
        output.line(
            OutputStyle::Info,
            &format!("Running {}", display_command(command)),
        );
        let mut process = Command::new(&command.program);
        baas_term::processor::configure_host_command(&mut process);
        process.args(&command.args);
        if let Some(cwd) = &command.cwd {
            process.current_dir(cwd);
        }
        for (key, value) in &command.env {
            process.env(key, value);
        }
        #[cfg(target_os = "windows")]
        {
            use std::os::windows::process::CommandExt;
            process.creation_flags(0x08000000);
        }
        #[cfg(unix)]
        if command.detached {
            use std::os::unix::process::CommandExt;
            process.process_group(0);
        }
        if command.detached {
            let mut child = process
                .spawn()
                .map_err(|error| UpdaterError::Environment(error.to_string()))?;
            if let Some(pid_file) = &command.detached_pid_file {
                write_detached_pid_file(pid_file, child.id())?;
            }
            std::thread::spawn(move || {
                let _ = child.wait();
            });
            return Ok(());
        }

        if appimage_pip(command) {
            // Keep the compiler's stdout visible and inspect stderr on failure.
            let result = process
                .stdout(std::process::Stdio::inherit())
                .output()
                .map_err(|error| UpdaterError::Local(format!("Cannot start uv: {error}")))?;
            let detail = String::from_utf8_lossy(&result.stderr);
            if !detail.is_empty() {
                output.line(OutputStyle::Info, detail.trim_end());
            }
            return if result.status.success() {
                Ok(())
            } else {
                Err(pip_failure(&detail, &result.status.to_string()))
            };
        }

        let status = process
            .status()
            .map_err(|error| UpdaterError::Environment(error.to_string()))?;
        if status.success() {
            Ok(())
        } else {
            Err(UpdaterError::Environment(format!(
                "command failed: {}",
                display_command(command)
            )))
        }
    }
}

/// Performs the write detached pid file operation.
fn write_detached_pid_file(path: &Path, pid: u32) -> UpdaterResult<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, pid.to_string())?;
    Ok(())
}

/// Real asset downloader using blocking reqwest.
#[derive(Debug, Clone, Copy, Default)]
pub struct ReqwestDownloader;

impl AssetDownloader for ReqwestDownloader {
    /// Handles the download workflow.
    fn download<O: OutputSink + ?Sized>(&self, url: &str, output: &O) -> UpdaterResult<Vec<u8>> {
        output.line(OutputStyle::Info, &format!("Downloading {url}"));
        let mut response = reqwest::blocking::get(url)
            .and_then(reqwest::blocking::Response::error_for_status)
            .map_err(|error| UpdaterError::Network(error.to_string()))?;
        let total = response.content_length().unwrap_or(0).max(1);
        let started = Instant::now();
        let mut bytes = Vec::new();
        if let Some(term) = output.thread_output() {
            let label = download_label(url);
            term.with_progress_bar(label, total, 30, "download complete", |progress| {
                let mut buffer = [0_u8; 64 * 1024];
                loop {
                    let read = response
                        .read(&mut buffer)
                        .map_err(|error| error.to_string())?;
                    if read == 0 {
                        break;
                    }
                    bytes.extend_from_slice(&buffer[..read]);
                    progress.set(
                        bytes.len() as u64,
                        download_detail(bytes.len() as u64, total, started),
                    );
                }
                Ok(())
            })
            .map_err(UpdaterError::Network)?;
        } else {
            response
                .read_to_end(&mut bytes)
                .map_err(|error| UpdaterError::Network(error.to_string()))?;
        }
        Ok(bytes)
    }

    fn download_with_cancellation<O: OutputSink + ?Sized>(
        &self,
        url: &str,
        output: &O,
        cancelled: &dyn Fn() -> bool,
        max_bytes: usize,
    ) -> UpdaterResult<Vec<u8>> {
        if cancelled() {
            return Err(UpdaterError::Cancelled);
        }
        output.line(OutputStyle::Info, &format!("Downloading {url}"));
        let client = reqwest::blocking::Client::builder()
            .connect_timeout(Duration::from_secs(10))
            // Blocking reqwest applies this timeout separately to each read,
            // so a slow but progressing download is not cut off as a whole.
            .timeout(Duration::from_secs(30))
            .build()
            .map_err(|error| UpdaterError::Network(error.to_string()))?;
        let mut response = client
            .get(url)
            .send()
            .and_then(reqwest::blocking::Response::error_for_status)
            .map_err(|error| UpdaterError::Network(error.to_string()))?;
        if response
            .content_length()
            .is_some_and(|length| length > max_bytes as u64)
        {
            return Err(UpdaterError::Network(
                "download exceeds size limit".to_string(),
            ));
        }
        let total = response.content_length().unwrap_or(0).max(1);
        let started = Instant::now();
        let mut bytes = Vec::new();
        if let Some(term) = output.thread_output() {
            let label = download_label(url);
            term.with_progress_bar(label, total, 30, "download complete", |progress| {
                let mut buffer = [0_u8; 64 * 1024];
                loop {
                    if cancelled() {
                        return Err("download cancelled".to_string());
                    }
                    let read = response
                        .read(&mut buffer)
                        .map_err(|error| error.to_string())?;
                    if read == 0 {
                        break;
                    }
                    if bytes.len().saturating_add(read) > max_bytes {
                        return Err("download exceeds size limit".to_string());
                    }
                    bytes.extend_from_slice(&buffer[..read]);
                    progress.set(
                        bytes.len() as u64,
                        download_detail(bytes.len() as u64, total, started),
                    );
                }
                Ok(())
            })
            .map_err(|error| {
                if cancelled() {
                    UpdaterError::Cancelled
                } else {
                    UpdaterError::Network(error)
                }
            })?;
        } else {
            let mut buffer = [0_u8; 64 * 1024];
            loop {
                if cancelled() {
                    return Err(UpdaterError::Cancelled);
                }
                let read = response
                    .read(&mut buffer)
                    .map_err(|error| UpdaterError::Network(error.to_string()))?;
                if read == 0 {
                    break;
                }
                if bytes.len().saturating_add(read) > max_bytes {
                    return Err(UpdaterError::Network(
                        "download exceeds size limit".to_string(),
                    ));
                }
                bytes.extend_from_slice(&buffer[..read]);
            }
        }
        if cancelled() {
            return Err(UpdaterError::Cancelled);
        }
        Ok(bytes)
    }
}

/// Handles the download label workflow.
fn download_label(url: &str) -> String {
    url.rsplit('/')
        .next()
        .filter(|value| !value.is_empty())
        .unwrap_or("download")
        .chars()
        .take(18)
        .collect()
}

/// Handles the download detail workflow.
fn download_detail(current: u64, total: u64, started: Instant) -> String {
    let elapsed = started.elapsed().as_secs_f64().max(0.001);
    let speed = current as f64 / elapsed;
    format!(
        "{} / {} at {}/s",
        format_bytes(current),
        format_bytes(total),
        format_bytes(speed as u64)
    )
}

/// Returns the format bytes result.
fn format_bytes(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["B", "KiB", "MiB", "GiB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit + 1 < UNITS.len() {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} {}", UNITS[unit])
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

/// Environment source list that must be ranked before use.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EnvironmentSourceKind {
    /// UV binary download source.
    Uv,
    /// CPython mirror passed to `UV_PYTHON_INSTALL_MIRROR`.
    Cpython,
    /// Python package index passed to UV pip.
    Pypi,
}

impl EnvironmentSourceKind {
    /// Stable file-name prefix for persisted ranking.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Uv => "uv",
            Self::Cpython => "cpython",
            Self::Pypi => "pypi",
        }
    }
}

/// HTTP source probe used for UV, CPython, and PyPI source ranking.
#[derive(Debug, Clone, Copy, Default)]
pub struct HttpSourceProbe;

impl SourceProbe for HttpSourceProbe {
    /// Handles the measure workflow.
    fn measure(&self, url: &str) -> UpdaterResult<Duration> {
        let client = reqwest::blocking::Client::builder()
            .timeout(Duration::from_secs(5))
            .build()
            .map_err(|error| UpdaterError::Network(error.to_string()))?;
        let start = Instant::now();
        let head = client.head(url).send();
        let ok = match head {
            Ok(response)
                if response.status().is_success() || response.status().is_redirection() =>
            {
                true
            }
            _ => client
                .get(url)
                .header(reqwest::header::RANGE, "bytes=0-0")
                .send()
                .map(|response| {
                    response.status().is_success() || response.status().is_redirection()
                })
                .unwrap_or(false),
        };
        if ok {
            Ok(start.elapsed())
        } else {
            Err(UpdaterError::Network(format!(
                "source probe failed for {url}"
            )))
        }
    }
}

/// Environment setup manager.
pub struct EnvironmentManager<R, D> {
    runner: R,
    downloader: D,
}

impl<R: ProcessRunner, D: AssetDownloader> EnvironmentManager<R, D> {
    /// Creates an environment manager.
    pub fn new(runner: R, downloader: D) -> Self {
        Self { runner, downloader }
    }

    /// Prepares UV and Python unless a custom interpreter is configured.
    pub fn prepare<O: OutputSink + ?Sized>(
        &self,
        config: &UpdaterConfig,
        output: &O,
    ) -> UpdaterResult<()> {
        self.prepare_with_ranking(config, None, output)
    }

    /// Prepares UV and Python using ranked UV and CPython sources.
    pub fn prepare_with_ranking<O: OutputSink + ?Sized>(
        &self,
        config: &UpdaterConfig,
        ranking_dir: Option<&Path>,
        output: &O,
    ) -> UpdaterResult<()> {
        if !uses_managed_runtime(config) {
            output.line(
                OutputStyle::Info,
                "Custom Python interpreter configured; skipping managed UV setup",
            );
            return Ok(());
        }

        if !uv_executable(config).exists() {
            let _ = with_environment_source_failover(
                EnvironmentSourceKind::Uv,
                config,
                ranking_dir,
                &HttpSourceProbe,
                output,
                |url| ensure_uv_installed_from(config, url, &self.downloader, output),
            )?;
        } else {
            output.line(OutputStyle::Success, "uv is already installed");
        }

        if managed_python_configured(config) {
            output.line(OutputStyle::Success, "Python virtual environment exists");
        } else {
            let _ = with_environment_source_failover(
                EnvironmentSourceKind::Cpython,
                config,
                ranking_dir,
                &HttpSourceProbe,
                output,
                |url| {
                    with_cpython_install_mirror(
                        url,
                        &self.downloader,
                        output,
                        &|| false,
                        |mirror| {
                            self.runner.run(
                                &uv_python_install_command_with_mirror(config, mirror),
                                output,
                            )
                        },
                    )
                },
            )?;
            self.runner.run(&uv_venv_command(config), output)?;
        }
        Ok(())
    }

    /// Synchronizes Python dependencies with UV.
    pub fn sync_dependencies(
        &self,
        config: &UpdaterConfig,
        output: &(impl OutputSink + ?Sized),
    ) -> UpdaterResult<()> {
        self.sync_dependencies_with_ranking(config, None, output)
    }

    /// Synchronizes Python dependencies using a ranked PyPI index.
    pub fn sync_dependencies_with_ranking(
        &self,
        config: &UpdaterConfig,
        ranking_dir: Option<&Path>,
        output: &(impl OutputSink + ?Sized),
    ) -> UpdaterResult<()> {
        if !uses_managed_runtime(config) {
            output.line(
                OutputStyle::Info,
                "Custom Python interpreter configured; skipping UV dependency sync",
            );
            return Ok(());
        }

        let requirements = requirements_path(config)
            .ok_or_else(|| UpdaterError::Environment("requirements file not found".to_string()))?;
        check_appimage_python(config, |check| self.runner.run(check, output))?;
        let (pypi_index, dependencies_changed) = with_environment_source_failover(
            EnvironmentSourceKind::Pypi,
            config,
            ranking_dir,
            &HttpSourceProbe,
            output,
            |url| {
                if requirements_compile_cached(config, &requirements, url)? {
                    output.line(
                        OutputStyle::Success,
                        "requirements unchanged; skipping uv compile and sync",
                    );
                    return Ok(false);
                }
                self.runner.run(
                    &uv_compile_command_with_index(config, &requirements, url),
                    output,
                )?;
                self.runner
                    .run(&uv_sync_command_with_index(config, url), output)?;
                Ok(true)
            },
        )?;
        check_appimage_dependencies(config, output, |check| self.runner.run(check, output))?;
        if dependencies_changed {
            save_requirements_cache(config, &requirements, &pypi_index)?;
        }
        cleanup_uv_cache_after_sync(config, output, |command| self.runner.run(command, output))?;
        Ok(())
    }

    /// Launches the backend service script.
    pub fn launch_backend(
        &self,
        config: &UpdaterConfig,
        port: u16,
        output: &(impl OutputSink + ?Sized),
    ) -> UpdaterResult<()> {
        let command = launch_backend_command(config, port);
        self.runner.run(&command, output)
    }
}

/// Returns true when updater-managed UV/Python should be used.
pub fn uses_managed_runtime(config: &UpdaterConfig) -> bool {
    config
        .python
        .runtime_path
        .trim()
        .eq_ignore_ascii_case("default")
}

/// Returns the UV executable path.
pub fn uv_executable(config: &UpdaterConfig) -> PathBuf {
    let name = if cfg!(target_os = "windows") {
        "uv.exe"
    } else {
        "uv"
    };
    config.toolkit_dir().join("uv").join(name)
}

/// Returns the managed virtual environment Python path.
pub fn venv_python(config: &UpdaterConfig) -> PathBuf {
    if cfg!(target_os = "windows") {
        config
            .baas_root()
            .join(".venv")
            .join("Scripts")
            .join("python.exe")
    } else {
        config.baas_root().join(".venv").join("bin").join("python")
    }
}

/// Returns true when the managed Python environment already exists.
pub fn managed_python_configured(config: &UpdaterConfig) -> bool {
    venv_python(config).exists()
}

/// The Python used by an isolated wheel build can fail even if .venv starts.
pub(crate) fn appimage_pip(command: &CommandSpec) -> bool {
    command.args.first().is_some_and(|arg| arg == "pip")
        && baas_term::processor::appimage_root().is_some()
}

pub(crate) fn pip_failure(detail: &str, status: &str) -> UpdaterError {
    if detail.contains("No module named 'encodings'")
        || detail.contains("init_fs_encoding")
        || detail.contains("failed to get the Python codec of the filesystem encoding")
    {
        return UpdaterError::Local(
            "Python failed to load encodings during uv dependency setup. Check .venv, PYTHONHOME and PYTHONPATH.".into(),
        );
    }
    if detail.contains("No space left on device") || detail.contains("Read-only file system") {
        return UpdaterError::Local("uv cannot write to local storage. Check disk space and permissions.".into());
    }
    if detail.contains("cryptography")
        && detail.contains("requires Python")
        && (detail.contains("but `3.9.0` is installed") || detail.contains("but `3.9.1` is installed"))
    {
        return UpdaterError::Local(
            "The selected cryptography package rejects this Python version. Check the managed .venv and use Python 3.9.25 or another compatible interpreter.".into(),
        );
    }
    UpdaterError::Environment(format!("uv pip failed ({status}). See the uv output for details."))
}

/// uv 0.9 can successfully sync packages whose metadata excludes the current
/// Python patch release. Warn outside source ranking, even for a cached venv.
/// Do not replace or block a previously working installation.
pub(crate) fn check_appimage_dependencies(
    config: &UpdaterConfig,
    output: &(impl OutputSink + ?Sized),
    run: impl FnOnce(&CommandSpec) -> UpdaterResult<()>,
) -> UpdaterResult<()> {
    if baas_term::processor::appimage_root().is_none() || !uses_managed_runtime(config) {
        return Ok(());
    }
    let check = CommandSpec::new(uv_executable(config))
        .arg("pip")
        .arg("check")
        .arg("--python")
        .arg(venv_python(config).to_string_lossy())
        .arg("--offline")
        .env("UV_CACHE_DIR", uv_cache_dir(config).to_string_lossy())
        .cwd(config.baas_root());
    match run(&check) {
        Err(UpdaterError::Cancelled) => return Err(UpdaterError::Cancelled),
        Err(error) => output.line(
            OutputStyle::Warning,
            &format!("Local dependency check failed: {}", error.message()),
        ),
        Ok(()) => {}
    }
    Ok(())
}

/// Check the managed interpreter before blaming a PyPI index for local failures.
/// Use the same environment as UV, without importing site packages.
pub(crate) fn check_appimage_python(
    config: &UpdaterConfig,
    run: impl FnOnce(&CommandSpec) -> UpdaterResult<()>,
) -> UpdaterResult<()> {
    if baas_term::processor::appimage_root().is_none() || !uses_managed_runtime(config) {
        return Ok(());
    }
    let check = CommandSpec::new(venv_python(config))
        .arg("-S")
        .arg("-c")
        .arg("import encodings")
        .cwd(config.baas_root());
    run(&check).map_err(local_python_error)
}

fn local_python_error(error: UpdaterError) -> UpdaterError {
    if error == UpdaterError::Cancelled {
        return error;
    }
    UpdaterError::Local(format!(
        "Managed Python startup failed before PyPI selection. Check .venv, PYTHONHOME and PYTHONPATH. {}",
        error.message()
    ))
}

/// Returns the runtime Python path used for launch commands.
pub fn runtime_python(config: &UpdaterConfig) -> PathBuf {
    if uses_managed_runtime(config) {
        venv_python(config)
    } else {
        PathBuf::from(&config.python.runtime_path)
    }
}

/// Returns the UV archive name for the current platform.
pub fn uv_archive_name_for(os: &str, arch: &str) -> UpdaterResult<&'static str> {
    match (os, arch) {
        ("windows", _) => Ok("uv-x86_64-pc-windows-msvc.zip"),
        ("macos", "aarch64") => Ok("uv-aarch64-apple-darwin.tar.gz"),
        ("macos", "x86_64") => Ok("uv-x86_64-apple-darwin.tar.gz"),
        ("linux", "aarch64") => Ok("uv-aarch64-unknown-linux-gnu.tar.gz"),
        ("linux", _) => Ok("uv-x86_64-unknown-linux-gnu.tar.gz"),
        _ => Err(UpdaterError::Environment(format!(
            "unsupported platform for uv: {os}/{arch}"
        ))),
    }
}

/// Builds the UV Python install command.
pub fn uv_python_install_command(config: &UpdaterConfig) -> CommandSpec {
    uv_python_install_command_with_mirror(config, CPYTHON_HEAD.main)
}

/// Requests a native managed interpreter, including legacy Apple Silicon configs.
fn managed_python_request(version: &str, os: &str, arch: &str) -> String {
    if os == "macos" && matches!(arch, "aarch64" | "x86_64") {
        // Python 3.9.0 has no Apple Silicon build. UV otherwise falls back to
        // x86_64, which fails without Rosetta and mismatches the ARM OCR binary.
        let version = if arch == "aarch64" && version == "3.9.0" {
            "3.9"
        } else {
            version
        };
        format!("cpython-{version}-macos-{arch}-none")
    } else {
        version.to_string()
    }
}

/// Builds the UV Python install command with an already-ranked CPython mirror.
pub fn uv_python_install_command_with_mirror(
    config: &UpdaterConfig,
    cpython_mirror: &str,
) -> CommandSpec {
    CommandSpec::new(uv_executable(config))
        .arg("python")
        .arg("install")
        .arg(managed_python_request(
            &config.python.python_version,
            std::env::consts::OS,
            std::env::consts::ARCH,
        ))
        .env(
            "UV_PYTHON_INSTALL_DIR",
            uv_python_install_dir(config).to_string_lossy().as_ref(),
        )
        .env("UV_PYTHON_INSTALL_MIRROR", cpython_mirror)
        .env("UV_CACHE_DIR", uv_cache_dir(config).to_string_lossy())
}

/// Builds the UV virtual environment command.
pub fn uv_venv_command(config: &UpdaterConfig) -> CommandSpec {
    CommandSpec::new(uv_executable(config))
        .arg("venv")
        .arg(config.baas_root().join(".venv").to_string_lossy())
        .arg("--python")
        .arg(managed_python_request(
            &config.python.python_version,
            std::env::consts::OS,
            std::env::consts::ARCH,
        ))
        .env(
            "UV_PYTHON_INSTALL_DIR",
            uv_python_install_dir(config).to_string_lossy().as_ref(),
        )
        .env("UV_CACHE_DIR", uv_cache_dir(config).to_string_lossy())
        .cwd(config.baas_root())
}

/// Builds the UV pip compile command.
pub fn uv_compile_command(config: &UpdaterConfig, requirements: &Path) -> CommandSpec {
    let index = default_pypi_index(config);
    uv_compile_command_with_index(config, requirements, &index)
}

/// Builds the UV pip compile command with an already-ranked PyPI index.
pub fn uv_compile_command_with_index(
    config: &UpdaterConfig,
    requirements: &Path,
    pypi_index: &str,
) -> CommandSpec {
    let lock_path = config.baas_root().join("requirements.service.lock");
    uv_pip_command_with_index(config, pypi_index)
        .arg("compile")
        .arg(requirements.to_string_lossy())
        .arg("-o")
        .arg(lock_path.to_string_lossy())
}

/// Builds the UV pip sync command.
pub fn uv_sync_command(config: &UpdaterConfig) -> CommandSpec {
    let index = default_pypi_index(config);
    uv_sync_command_with_index(config, &index)
}

/// Builds the UV pip sync command with an already-ranked PyPI index.
pub fn uv_sync_command_with_index(config: &UpdaterConfig, pypi_index: &str) -> CommandSpec {
    uv_pip_command_with_index(config, pypi_index)
        .arg("sync")
        // A cache-independent environment remains valid after successful cleanup,
        // even when the caller's environment or uv.toml requests symlinks.
        .arg("--link-mode")
        .arg("hardlink")
        .arg(
            config
                .baas_root()
                .join("requirements.service.lock")
                .to_string_lossy(),
        )
        .env(
            "UV_PYTHON_INSTALL_DIR",
            uv_python_install_dir(config).to_string_lossy().as_ref(),
        )
}

/// Builds a UV-owned cleanup command scoped to this installation's cache.
pub fn uv_cache_clean_command(config: &UpdaterConfig) -> CommandSpec {
    let cache = uv_cache_dir(config);
    let cache = cache.canonicalize().unwrap_or(cache);
    CommandSpec::new(uv_executable(config))
        .arg("--no-progress")
        .arg("--cache-dir")
        .arg(cache.to_string_lossy())
        .arg("cache")
        .arg("clean")
        .env("UV_CACHE_DIR", cache.to_string_lossy())
        .env("UV_LOCK_TIMEOUT", "5")
        .env(
            "UV_PYTHON_INSTALL_DIR",
            uv_python_install_dir(config).to_string_lossy().as_ref(),
        )
        .cwd(config.baas_root())
}

/// Successful installs may release wheel/build artifacts, including older retained
/// caches on the requirements fast path. Failed/cancelled dependency sync never calls this.
/// UV owns its locking and removal; never recursively delete its cache ourselves.
pub fn cleanup_uv_cache_after_sync(
    config: &UpdaterConfig,
    output: &(impl OutputSink + ?Sized),
    run: impl FnOnce(&CommandSpec) -> UpdaterResult<()>,
) -> UpdaterResult<bool> {
    let command = match checked_uv_cache_clean_command(config) {
        Ok(Some(command)) => command,
        Ok(None) => return Ok(false),
        Err(error) => {
            output.line(
                OutputStyle::Warning,
                &format!("UV cache retained: {}", error.message()),
            );
            return Ok(false);
        }
    };
    match run(&command) {
        Ok(()) => {
            output.line(
                OutputStyle::Success,
                "Installed dependencies are ready; UV cache cleaned",
            );
            Ok(true)
        }
        Err(UpdaterError::Cancelled) => Err(UpdaterError::Cancelled),
        Err(error) => {
            output.line(
                OutputStyle::Warning,
                &format!(
                    "Dependencies are installed; UV cache cleanup deferred: {}",
                    error.message()
                ),
            );
            Ok(false)
        }
    }
}

fn checked_uv_cache_clean_command(config: &UpdaterConfig) -> UpdaterResult<Option<CommandSpec>> {
    if !uses_managed_runtime(config) {
        return Ok(None);
    }
    let cache = uv_cache_dir(config);
    if !cache.try_exists()? {
        return Ok(None);
    }
    let metadata = fs::symlink_metadata(&cache)?;
    if metadata.file_type().is_symlink() || !metadata.is_dir() {
        return Err(UpdaterError::Environment(
            "cache path is not an owned directory".to_string(),
        ));
    }
    let root = config.baas_root().canonicalize()?;
    let cache = cache.canonicalize()?;
    if cache == root || !cache.starts_with(&root) {
        return Err(UpdaterError::Environment(
            "cache resolves outside the installation".to_string(),
        ));
    }
    for protected in [
        config.baas_root().join(".venv"),
        uv_python_install_dir(config),
    ] {
        if protected.try_exists()? {
            let protected = protected.canonicalize()?;
            if cache.starts_with(&protected) || protected.starts_with(&cache) {
                return Err(UpdaterError::Environment(
                    "cache overlaps the installed Python environment".to_string(),
                ));
            }
        }
    }
    // UV leaves these control files after a successful clean. Avoid launching a
    // maintenance process on every warm start when no package artifacts remain.
    if !fs::read_dir(&cache)?.any(|entry| match entry {
        Ok(entry) => !matches!(
            entry.file_name().to_str(),
            Some(".lock" | "CACHEDIR.TAG" | ".gitignore")
        ),
        Err(_) => true,
    }) {
        return Ok(None);
    }
    let venv = config.baas_root().join(".venv");
    if venv.try_exists()? {
        let venv = venv.canonicalize()?;
        if !venv.starts_with(&root) {
            return Err(UpdaterError::Environment(
                "virtual environment resolves outside the installation".to_string(),
            ));
        }
        let mut directories = vec![venv.clone()];
        let mut visited = BTreeSet::new();
        while let Some(directory) = directories.pop() {
            let directory = directory.canonicalize()?;
            if !directory.starts_with(&venv) {
                return Err(UpdaterError::Environment(
                    "virtual environment contains an external linked directory".to_string(),
                ));
            }
            if !visited.insert(directory.clone()) {
                continue;
            }
            for entry in fs::read_dir(directory)? {
                let entry = entry?;
                let kind = entry.file_type()?;
                if kind.is_symlink() {
                    let target = entry.path().canonicalize()?;
                    if target.starts_with(&cache) {
                        return Err(UpdaterError::Environment(
                            "the existing virtual environment still uses cache symlinks"
                                .to_string(),
                        ));
                    }
                    if target.is_dir() && !target.starts_with(&venv) {
                        return Err(UpdaterError::Environment(
                            "virtual environment contains an external linked directory".to_string(),
                        ));
                    }
                } else if kind.is_dir() {
                    directories.push(entry.path());
                }
            }
        }
    }
    Ok(Some(uv_cache_clean_command(config)))
}

/// Resolves the backend entry from the client's working directory, even
/// when a portable installation stores its root as ".".
pub fn backend_service_path(config: &UpdaterConfig) -> std::io::Result<PathBuf> {
    std::path::absolute(config.baas_root().join("main.service.py"))
}

/// Builds the backend launch command.
pub fn launch_backend_command(config: &UpdaterConfig, port: u16) -> CommandSpec {
    let entry = backend_service_path(config)
        .unwrap_or_else(|_| config.baas_root().join("main.service.py"));
    CommandSpec::new(runtime_python(config))
        .arg(entry.to_string_lossy())
        .arg("--host")
        .arg("127.0.0.1")
        .arg("--port")
        .arg(port.to_string())
        .arg("--no-ocr-update-check")
        .cwd(config.baas_root())
        .detached()
        .detached_pid_file(backend_pid_path(config))
}

/// Builds the backend launch command with Windows named-pipe transport enabled.
pub fn launch_backend_pipe_command(
    config: &UpdaterConfig,
    port: u16,
    pipe_name: &str,
) -> CommandSpec {
    let mut command = launch_backend_command(config, port);
    command.args.push("--pipe-name".to_string());
    command.args.push(pipe_name.to_string());
    command
}

/// Builds the backend launch command for an already-created shared-memory endpoint.
pub fn launch_backend_shm_command(
    config: &UpdaterConfig,
    port: u16,
    shm_name: &str,
) -> CommandSpec {
    let mut command = launch_backend_command(config, port);
    #[cfg(target_os = "macos")]
    if needs_legacy_macos_peer(&config.baas_root()) {
        let launcher = config
            .baas_root()
            .join(".baas-updater/darwin/launch_shm.py");
        let launcher = std::path::absolute(&launcher).unwrap_or(launcher);
        command
            .args
            .insert(0, launcher.to_string_lossy().into_owned());
    }
    command.args.push("--shm-name".to_string());
    command.args.push(shm_name.to_string());
    command
}

/// Reject a backend replaced by an older release before waiting for SHM READY.
/// Remote updates may predate the desktop adapter, even when setup.toml still
/// retains `transport = "shm"` from the previous local build.
pub fn validate_backend_shm_support(config: &UpdaterConfig) -> UpdaterResult<()> {
    let root = config.baas_root();
    let entry = root.join("main.service.py");
    let entry_source = fs::read_to_string(&entry).unwrap_or_default();
    let missing = if !entry_source.contains("--shm-name") {
        Some("main.service.py --shm-name support".to_string())
    } else {
        [
            "service/transport/shm_native.py",
            "service/transport/shm_budget.py",
            "service/transport/shm_endpoint.py",
            "service/transport/shm_server.py",
        ]
        .into_iter()
        .find(|path| !root.join(path).is_file())
        .map(str::to_string)
        .or_else(|| {
            let app = fs::read_to_string(root.join("service/app.py")).unwrap_or_default();
            (!app.contains("BAAS_SHM_NAME")).then(|| "service/app.py SHM startup".to_string())
        })
    };
    if let Some(missing) = missing {
        return Err(UpdaterError::Environment(format!(
            "Backend at {} does not support shared-memory transport: missing {missing}. \
             A backend update may have replaced the matching local build. \
             Restore the matching baas-dev backend, or select WebSocket in setup to use this older backend.",
            root.display()
        )));
    }
    #[cfg(target_os = "macos")]
    if needs_legacy_macos_peer(&root) {
        prepare_legacy_macos_peer(&root)?;
    }
    #[cfg(target_os = "linux")]
    {
        let native =
            fs::read_to_string(root.join("service/transport/shm_native.py")).unwrap_or_default();
        if !native.contains("class _PosixSharedMemorySession") {
            return Err(UpdaterError::Environment(format!(
                "Backend at {} does not support Linux shared-memory transport. \
                 Update the baas-dev backend, or select Pipe or WebSocket in setup.",
                root.display()
            )));
        }
    }
    Ok(())
}

/// The backend owns Darwin dispatch. A private launcher supports older SHM releases.
#[cfg(target_os = "macos")]
fn needs_legacy_macos_peer(root: &Path) -> bool {
    root.join("service/transport/shm_native.py").is_file()
        && !root.join("service/transport/shm_macos.py").is_file()
}

#[cfg(target_os = "macos")]
fn prepare_legacy_macos_peer(root: &Path) -> UpdaterResult<()> {
    use std::io::Write;
    let directory = root.join(".baas-updater/darwin");
    fs::create_dir_all(&directory)?;
    for (name, content) in [
        (
            "launch_shm.py",
            include_bytes!(concat!(env!("OUT_DIR"), "/launch_shm.py")).as_slice(),
        ),
        (
            "shm_macos.py",
            include_bytes!(concat!(env!("OUT_DIR"), "/shm_macos.py")).as_slice(),
        ),
    ] {
        let path = directory.join(name);
        if fs::read(&path).ok().as_deref() != Some(content) {
            let mut temp = tempfile::NamedTempFile::new_in(&directory)?;
            temp.write_all(content)?;
            temp.persist(path).map_err(|error| error.error)?;
        }
    }
    Ok(())
}

/// Returns the pid file used for the currently launched backend process.
pub fn backend_pid_path(config: &UpdaterConfig) -> PathBuf {
    config.baas_root().join(".baas-updater").join("backend.pid")
}

/// Finds the service requirements file for the current platform.
pub fn requirements_path(config: &UpdaterConfig) -> Option<PathBuf> {
    let root = config.baas_root();
    let candidates = if cfg!(target_os = "windows") {
        vec![
            root.join("requirements.service.windows.txt"),
            root.join("deploy")
                .join("service")
                .join("requirements.service.windows.txt"),
            root.join("requirements.txt"),
        ]
    } else {
        vec![
            root.join("deploy")
                .join("service")
                .join("requirements.service.linux.txt"),
            root.join("requirements-linux.txt"),
            root.join("requirements.txt"),
        ]
    };
    candidates.into_iter().find(|path| path.exists())
}

/// Performs the install uv archive from operation.
fn install_uv_archive_from(
    config: &UpdaterConfig,
    url: &str,
    downloader: &impl AssetDownloader,
    output: &(impl OutputSink + ?Sized),
) -> UpdaterResult<()> {
    let bytes = downloader.download(url, output)?;
    let uv_dir = config.toolkit_dir().join("uv");
    fs::create_dir_all(&uv_dir)?;
    if url.ends_with(".zip") {
        let mut archive = ZipArchive::new(Cursor::new(bytes))?;
        archive.extract(&uv_dir)?;
    } else {
        let tar = GzDecoder::new(Cursor::new(bytes));
        let mut archive = Archive::new(tar);
        archive.unpack(&uv_dir)?;
    }
    flatten_uv_executable(&uv_dir, &uv_executable(config))?;
    output.line(OutputStyle::Success, "uv installed");
    Ok(())
}

/// Ensures the UV executable exists, downloading and extracting it when needed.
pub fn ensure_uv_installed(
    config: &UpdaterConfig,
    downloader: &impl AssetDownloader,
    output: &(impl OutputSink + ?Sized),
) -> UpdaterResult<()> {
    let archive_name = uv_archive_name_for(std::env::consts::OS, std::env::consts::ARCH)?;
    let url = format!(
        "{}/{}",
        UV_SRC_HEAD.main.trim_end_matches('/'),
        archive_name
    );
    ensure_uv_installed_from(config, &url, downloader, output)
}

/// Ensures UV exists by downloading from an already-ranked UV archive URL.
pub fn ensure_uv_installed_from(
    config: &UpdaterConfig,
    url: &str,
    downloader: &impl AssetDownloader,
    output: &(impl OutputSink + ?Sized),
) -> UpdaterResult<()> {
    let uv_path = uv_executable(config);
    if uv_path.exists() {
        output.line(OutputStyle::Success, "uv is already installed");
        return Ok(());
    }
    install_uv_archive_from(config, url, downloader, output)
}

/// Handles the flatten uv executable workflow.
fn flatten_uv_executable(uv_dir: &Path, target: &Path) -> UpdaterResult<()> {
    if target.exists() {
        return Ok(());
    }
    let name = target
        .file_name()
        .ok_or_else(|| UpdaterError::Environment("invalid uv executable path".to_string()))?;
    if let Some(found) = find_file(uv_dir, name) {
        fs::rename(found, target)?;
    }
    Ok(())
}

/// Returns the find file result.
fn find_file(dir: &Path, filename: &std::ffi::OsStr) -> Option<PathBuf> {
    for entry in fs::read_dir(dir).ok()?.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if let Some(found) = find_file(&path, filename) {
                return Some(found);
            }
        } else if path.file_name() == Some(filename) {
            return Some(path);
        }
    }
    None
}

/// Handles the uv pip command with index workflow.
fn uv_pip_command_with_index(config: &UpdaterConfig, index: &str) -> CommandSpec {
    CommandSpec::new(uv_executable(config))
        .arg("pip")
        .env("UV_INDEX", index)
        .env("UV_DEFAULT_INDEX", index)
        .env("UV_CACHE_DIR", uv_cache_dir(config).to_string_lossy())
        .env(
            "UV_PYTHON_INSTALL_DIR",
            uv_python_install_dir(config).to_string_lossy().as_ref(),
        )
        .env(
            "VIRTUAL_ENV",
            config.baas_root().join(".venv").to_string_lossy(),
        )
        .cwd(config.baas_root())
}

/// Returns the dependency lock path generated by `uv pip compile`.
pub fn requirements_lock_path(config: &UpdaterConfig) -> PathBuf {
    config.baas_root().join("requirements.service.lock")
}

/// Returns true when cached requirements metadata matches current inputs.
pub fn requirements_compile_cached(
    config: &UpdaterConfig,
    requirements: &Path,
    pypi_index: &str,
) -> UpdaterResult<bool> {
    let cache_path = requirements_cache_path(config);
    let lock_path = requirements_lock_path(config);
    if !cache_path.exists() || !lock_path.exists() {
        return Ok(false);
    }
    let content = fs::read_to_string(cache_path)?;
    let cache: RequirementsCompileCache =
        serde_json::from_str(&content).map_err(|error| UpdaterError::Config(error.to_string()))?;
    Ok(
        cache.requirements_path == normalize_cache_path(requirements)
            && cache.requirements_sha256 == sha256_file(requirements)?
            && cache.pypi_index == pypi_index
            && cache.lock_path == normalize_cache_path(&lock_path)
            && cache.lock_sha256 == sha256_file(&lock_path)?,
    )
}

/// Persists requirements compile cache metadata.
pub fn save_requirements_cache(
    config: &UpdaterConfig,
    requirements: &Path,
    pypi_index: &str,
) -> UpdaterResult<()> {
    let lock_path = requirements_lock_path(config);
    let cache = RequirementsCompileCache {
        requirements_path: normalize_cache_path(requirements),
        requirements_sha256: sha256_file(requirements)?,
        pypi_index: pypi_index.to_string(),
        lock_path: normalize_cache_path(&lock_path),
        lock_sha256: sha256_file(&lock_path)?,
    };
    let path = requirements_cache_path(config);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(
        path,
        serde_json::to_string_pretty(&cache)
            .map_err(|error| UpdaterError::Config(error.to_string()))?,
    )?;
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RequirementsCompileCache {
    requirements_path: String,
    requirements_sha256: String,
    pypi_index: String,
    lock_path: String,
    lock_sha256: String,
}

/// Handles the requirements cache path workflow.
fn requirements_cache_path(config: &UpdaterConfig) -> PathBuf {
    config
        .baas_root()
        .join(".baas-updater")
        .join("requirements-cache.json")
}

/// Returns the normalize cache path result.
fn normalize_cache_path(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

/// Handles the sha256 file workflow.
fn sha256_file(path: &Path) -> UpdaterResult<String> {
    let bytes = fs::read(path)?;
    let digest = Sha256::digest(&bytes);
    Ok(digest.iter().map(|byte| format!("{byte:02x}")).collect())
}

/// Handles the default pypi index workflow.
fn default_pypi_index(config: &UpdaterConfig) -> String {
    config
        .general
        .source_list
        .first()
        .cloned()
        .unwrap_or_else(|| "https://pypi.org/simple".to_string())
}

/// Runs a real environment operation with persistent source failover.
pub(crate) fn with_environment_source_failover<P, T, F>(
    kind: EnvironmentSourceKind,
    config: &UpdaterConfig,
    ranking_dir: Option<&Path>,
    probe: &P,
    output: &(impl OutputSink + ?Sized),
    mut operation: F,
) -> UpdaterResult<(String, T)>
where
    P: SourceProbe + Clone + 'static,
    F: FnMut(&str) -> UpdaterResult<T>,
{
    let expected_urls = environment_source_urls(kind, config)?;
    let probe_urls = environment_source_probe_urls(kind, &expected_urls);
    let ranking_path = ranking_dir.map(|dir| dir.join(format!("{}.json", kind.as_str())));
    let mut selector = SourceSelector::load(ranking_path.as_deref(), &expected_urls)?;
    let mut last_error = None;

    loop {
        let url = match selector.next_source(&probe_urls, probe, output, kind.as_str()) {
            Ok(url) => url,
            Err(error) => {
                if kind == EnvironmentSourceKind::Pypi
                    && let Some(last) = &last_error
                {
                    return Err(UpdaterError::Environment(format!(
                        "Dependency setup failed across PyPI sources. Check the uv output for Python, package or network errors. Last error: {}",
                        UpdaterError::message(last)
                    )));
                }
                let detail = last_error
                    .map(|last: UpdaterError| format!("; last error: {}", last.message()))
                    .unwrap_or_default();
                return Err(UpdaterError::Environment(format!(
                    "{}{detail}",
                    error.message()
                )));
            }
        };
        match operation(&url) {
            Ok(value) => {
                selector.mark_succeeded(&url)?;
                return Ok((url, value));
            }
            Err(error @ (UpdaterError::Cancelled | UpdaterError::Local(_)
                | UpdaterError::Io(_) | UpdaterError::Config(_))) => return Err(error),
            Err(error) => {
                output.line(
                    OutputStyle::Warning,
                    &format!("{} source {url} failed: {}", kind.as_str(), error.message()),
                );
                selector.mark_failed(&url)?;
                last_error = Some(error);
            }
        }
    }
}

/// Returns the selected ranked URL for an environment source kind.
pub fn ranked_environment_source(
    kind: EnvironmentSourceKind,
    config: &UpdaterConfig,
    ranking_dir: Option<&Path>,
    probe: &impl SourceProbe,
) -> UpdaterResult<String> {
    ranked_environment_source_with_output(kind, config, ranking_dir, probe, &crate::NoopOutput)
}

/// Returns the selected ranked URL and renders source probing when possible.
pub fn ranked_environment_source_with_output(
    kind: EnvironmentSourceKind,
    config: &UpdaterConfig,
    ranking_dir: Option<&Path>,
    probe: &impl SourceProbe,
    output: &(impl OutputSink + ?Sized),
) -> UpdaterResult<String> {
    let expected_urls = environment_source_urls(kind, config)?;
    let source_probes = environment_source_probe_urls(kind, &expected_urls);
    let ranking_path = ranking_dir.map(|dir| dir.join(format!("{}.json", kind.as_str())));
    let previous = load_environment_ranking(ranking_path.as_deref(), &expected_urls)?;
    let previous_failed_cycles = previous
        .as_ref()
        .filter(|ranking| ranking.all_disabled())
        .map(|ranking| ranking.all_failed_cycles)
        .unwrap_or(0);
    let mut ranking = match previous {
        Some(ranking) if !ranking.all_disabled() => ranking,
        _ => match kind {
            EnvironmentSourceKind::Cpython => {
                benchmark_source_probes_with_output(&source_probes, probe, output)
            }
            _ => benchmark_sources_with_output(&expected_urls, probe, output),
        },
    };
    if ranking.all_disabled() {
        ranking.all_failed_cycles = previous_failed_cycles.saturating_add(1);
    } else {
        ranking.all_failed_cycles = 0;
    }
    if let Some(path) = &ranking_path {
        save_ranking(path, &ranking)?;
    }
    if ranking.all_disabled() && ranking.all_failed_cycles >= 3 {
        return Err(UpdaterError::Network(format!(
            "all {} sources failed three consecutive ranking cycles",
            kind.as_str()
        )));
    }
    first_active_source(&ranking).ok_or_else(|| {
        UpdaterError::Network(format!(
            "all {} sources failed during ranking",
            kind.as_str()
        ))
    })
}

/// Handles the environment source probe urls workflow.
fn environment_source_probe_urls(
    kind: EnvironmentSourceKind,
    source_urls: &[String],
) -> Vec<(String, String)> {
    source_urls
        .iter()
        .map(|url| {
            let probe_url = match kind {
                EnvironmentSourceKind::Cpython => cpython_probe_url(url),
                _ => url.clone(),
            };
            (url.clone(), probe_url)
        })
        .collect()
}

/// Handles the cpython probe url workflow.
fn cpython_probe_url(url: &str) -> String {
    url.trim_end_matches('/')
        .strip_suffix("/releases/download")
        .map(|base| format!("{base}/releases"))
        .unwrap_or_else(|| url.to_string())
}

/// Returns the load environment ranking result.
fn load_environment_ranking(
    path: Option<&Path>,
    expected_urls: &[String],
) -> UpdaterResult<Option<SourceRanking>> {
    let Some(path) = path else {
        return Ok(None);
    };
    if !path.exists() {
        return Ok(None);
    }
    let content = fs::read_to_string(path)?;
    let ranking: SourceRanking =
        serde_json::from_str(&content).map_err(|error| UpdaterError::Config(error.to_string()))?;
    Ok(ranking.matches_urls(expected_urls).then_some(ranking))
}

/// Returns the URL set for an environment source kind.
pub fn environment_source_urls(
    kind: EnvironmentSourceKind,
    config: &UpdaterConfig,
) -> UpdaterResult<Vec<String>> {
    match kind {
        EnvironmentSourceKind::Uv => {
            let archive_name = uv_archive_name_for(std::env::consts::OS, std::env::consts::ARCH)?;
            Ok(std::iter::once(UV_SRC_HEAD.main)
                .chain(UV_SRC_HEAD.proxy.iter().copied())
                .map(|head| format!("{}/{}", head.trim_end_matches('/'), archive_name))
                .collect())
        }
        EnvironmentSourceKind::Cpython => Ok(cpython_sources_for_platform(
            &config.python.python_version,
            std::env::consts::OS,
            std::env::consts::ARCH,
        )),
        EnvironmentSourceKind::Pypi => {
            let urls = if config.general.source_list.is_empty() {
                PYPI_SOURCE_LIST
                    .iter()
                    .map(|source| source.to_string())
                    .collect()
            } else {
                config.general.source_list.clone()
            };
            Ok(urls)
        }
    }
}

/// The project mirror currently contains only the Apple Silicon Python 3.9 archive.
fn cpython_sources_for_platform(version: &str, os: &str, arch: &str) -> Vec<String> {
    let mut urls = vec![CPYTHON_HEAD.main.to_string()];
    if os == "macos" && arch == "aarch64" && matches!(version, "3.9" | "3.9.0" | "3.9.25") {
        urls.extend(
            CPYTHON_MACOS_ARM64_MIRRORS
                .iter()
                .map(|source| source.to_string()),
        );
    }
    urls.extend(CPYTHON_HEAD.proxy.iter().map(|source| source.to_string()));
    urls
}

const GITCODE_PYTHON_RELEASE: &str = "20251031";
const GITCODE_PYTHON_ARCHIVE: &str =
    "cpython-3.9.25+20251031-aarch64-apple-darwin-install_only_stripped.tar.gz";
const GITCODE_PYTHON_SHA256: &str =
    "1dca0e37d56b7da3ec6a7d2f75cc72a2df3bd05751606300934b2dc6fd7026ea";
const GITCODE_PYTHON_SIZE: usize = 18_428_350;

/// GitCode rejects uv's User-Agent. Stage its verified archive locally for uv.
pub(crate) fn with_cpython_install_mirror<D, O, F, T>(
    mirror: &str,
    downloader: &D,
    output: &O,
    cancelled: &dyn Fn() -> bool,
    operation: F,
) -> UpdaterResult<T>
where
    D: AssetDownloader,
    O: OutputSink + ?Sized,
    F: FnOnce(&str) -> UpdaterResult<T>,
{
    if cancelled() {
        return Err(UpdaterError::Cancelled);
    }
    if mirror != CPYTHON_GITCODE_MIRROR {
        return operation(mirror);
    }
    with_verified_cpython_archive(
        mirror,
        downloader,
        output,
        cancelled,
        GITCODE_PYTHON_SHA256,
        operation,
    )
}

fn with_verified_cpython_archive<D, O, F, T>(
    mirror: &str,
    downloader: &D,
    output: &O,
    cancelled: &dyn Fn() -> bool,
    expected_sha256: &str,
    operation: F,
) -> UpdaterResult<T>
where
    D: AssetDownloader,
    O: OutputSink + ?Sized,
    F: FnOnce(&str) -> UpdaterResult<T>,
{
    let archive_url = format!(
        "{}/{}/{}",
        mirror.trim_end_matches('/'),
        GITCODE_PYTHON_RELEASE,
        GITCODE_PYTHON_ARCHIVE.replace('+', "%2B")
    );
    let bytes = downloader.download_with_cancellation(
        &archive_url,
        output,
        cancelled,
        GITCODE_PYTHON_SIZE,
    )?;
    let digest = Sha256::digest(&bytes);
    let actual_sha256: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();
    if actual_sha256 != expected_sha256 {
        return Err(UpdaterError::Environment(
            "GitCode Python archive SHA-256 does not match the expected value".to_string(),
        ));
    }
    if cancelled() {
        return Err(UpdaterError::Cancelled);
    }
    let temp = tempfile::tempdir()?;
    let release_dir = temp.path().join(GITCODE_PYTHON_RELEASE);
    fs::create_dir(&release_dir)?;
    fs::write(release_dir.join(GITCODE_PYTHON_ARCHIVE), &bytes)?;
    if cancelled() {
        return Err(UpdaterError::Cancelled);
    }
    let url = reqwest::Url::from_directory_path(temp.path()).map_err(|()| {
        UpdaterError::Environment("cannot convert Python staging directory to file URL".to_string())
    })?;
    operation(url.as_str().trim_end_matches('/'))
}

/// Handles the first active source workflow.
fn first_active_source(ranking: &SourceRanking) -> Option<String> {
    ranking
        .active_sources()
        .into_iter()
        .next()
        .map(|source| source.url)
}

/// Handles the uv cache dir workflow.
fn uv_cache_dir(config: &UpdaterConfig) -> PathBuf {
    config.toolkit_dir().join("uv").join("cache")
}

/// Handles the uv python install dir workflow.
fn uv_python_install_dir(config: &UpdaterConfig) -> PathBuf {
    config.toolkit_dir().join("uv").join("cpython")
}

/// Handles the display command workflow.
fn display_command(command: &CommandSpec) -> String {
    let mut parts = vec![command.program.to_string_lossy().to_string()];
    parts.extend(command.args.iter().cloned());
    parts.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::UpdaterConfig;
    use std::{
        sync::{Arc, Mutex},
        time::Duration,
    };

    #[derive(Default)]
    struct MockRunner {
        commands: Arc<Mutex<Vec<CommandSpec>>>,
    }

    impl ProcessRunner for MockRunner {
        /// Performs the run operation.
        fn run<O: OutputSink + ?Sized>(
            &self,
            command: &CommandSpec,
            _output: &O,
        ) -> UpdaterResult<()> {
            self.commands.lock().unwrap().push(command.clone());
            Ok(())
        }
    }

    struct EmptyDownloader;

    impl AssetDownloader for EmptyDownloader {
        /// Handles the download workflow.
        fn download<O: OutputSink + ?Sized>(
            &self,
            _url: &str,
            _output: &O,
        ) -> UpdaterResult<Vec<u8>> {
            Err(UpdaterError::Network("no network in test".to_string()))
        }
    }

    #[derive(Clone)]
    struct Probe {
        ok: Vec<String>,
    }

    impl SourceProbe for Probe {
        /// Handles the measure workflow.
        fn measure(&self, url: &str) -> UpdaterResult<Duration> {
            if self.ok.iter().any(|item| item == url) {
                Ok(Duration::from_millis(if url.contains("fast") {
                    1
                } else {
                    10
                }))
            } else {
                Err(UpdaterError::Network("down".to_string()))
            }
        }
    }

    /// Handles the config workflow.
    fn config(root: &Path) -> UpdaterConfig {
        let mut config = UpdaterConfig::default();
        config.paths.baas_root_path = root.to_string_lossy().to_string();
        config
    }

    /// Returns the resolves uv archive names result.
    #[test]
    fn resolves_uv_archive_names() {
        assert_eq!(
            uv_archive_name_for("windows", "x86_64").unwrap(),
            "uv-x86_64-pc-windows-msvc.zip"
        );
        assert_eq!(
            uv_archive_name_for("linux", "aarch64").unwrap(),
            "uv-aarch64-unknown-linux-gnu.tar.gz"
        );
    }

    #[test]
    fn apple_silicon_python_requests_do_not_fall_back_to_intel() {
        assert_eq!(
            managed_python_request("3.9.0", "macos", "aarch64"),
            "cpython-3.9-macos-aarch64-none"
        );
        assert_eq!(
            managed_python_request("3.11.0", "macos", "aarch64"),
            "cpython-3.11.0-macos-aarch64-none"
        );
        assert_eq!(
            managed_python_request("3.9.0", "macos", "x86_64"),
            "cpython-3.9.0-macos-x86_64-none"
        );
        assert_eq!(
            managed_python_request("3.11.0", "macos", "x86_64"),
            "cpython-3.11.0-macos-x86_64-none"
        );
        assert_eq!(
            managed_python_request("3.9.0", "windows", "x86_64"),
            "3.9.0"
        );
        assert_eq!(managed_python_request("3.9.0", "linux", "aarch64"), "3.9.0");
        let root = tempfile::tempdir().unwrap();
        let config = config(root.path());
        let install = uv_python_install_command(&config);
        let venv = uv_venv_command(&config);
        let python_arg = venv.args.iter().position(|arg| arg == "--python").unwrap() + 1;
        assert_eq!(install.args[2], venv.args[python_arg]);
    }

    /// Handles the custom runtime skips prepare and sync workflow.
    #[test]
    fn custom_runtime_skips_prepare_and_sync() {
        let root = tempfile::tempdir().unwrap();
        let mut config = config(root.path());
        config.python.runtime_path = "C:/Python/python.exe".to_string();
        let runner = MockRunner::default();
        let commands = Arc::clone(&runner.commands);
        let manager = EnvironmentManager::new(runner, EmptyDownloader);

        manager.prepare(&config, &crate::NoopOutput).unwrap();
        manager
            .sync_dependencies(&config, &crate::NoopOutput)
            .unwrap();

        assert!(commands.lock().unwrap().is_empty());
    }

    #[test]
    fn pipe_launch_keeps_the_same_backend_command_and_adds_one_endpoint() {
        let root = tempfile::tempdir().unwrap();
        let config = config(root.path());
        let websocket = launch_backend_command(&config, 8190);
        let pipe = launch_backend_pipe_command(&config, 8190, "test-pipe-endpoint");
        assert_eq!(pipe.program, websocket.program);
        assert_eq!(pipe.cwd, websocket.cwd);
        let mut expected = websocket.args;
        expected.extend(["--pipe-name".to_string(), "test-pipe-endpoint".to_string()]);
        assert_eq!(pipe.args, expected);
    }

    #[test]
    fn shm_launch_keeps_backend_options_and_does_not_enable_pipes() {
        let root = tempfile::tempdir().unwrap();
        let config = config(root.path());
        let websocket = launch_backend_command(&config, 8190);
        let shm = launch_backend_shm_command(&config, 8190, "baas-shm-test-endpoint");
        assert_eq!(shm.program, websocket.program);
        assert_eq!(shm.cwd, websocket.cwd);
        assert_eq!(shm.env, websocket.env);
        assert_eq!(shm.detached_pid_file, websocket.detached_pid_file);
        let mut expected = websocket.args;
        expected.extend([
            "--shm-name".to_string(),
            "baas-shm-test-endpoint".to_string(),
        ]);
        assert_eq!(shm.args, expected);
        assert!(!shm.args.iter().any(|arg| arg == "--pipe-name"));
    }

    #[test]
    fn shm_preflight_rejects_a_backend_updated_to_an_older_entry_point() {
        let root = tempfile::tempdir().unwrap();
        let config = config(root.path());
        fs::write(
            root.path().join("main.service.py"),
            "parser.add_argument('--pipe-name')",
        )
        .unwrap();
        let error = validate_backend_shm_support(&config).unwrap_err().message();
        assert!(error.contains("main.service.py --shm-name support"));
        assert!(error.contains("backend update"));
    }

    #[test]
    fn shm_preflight_detects_partial_overwrite_and_accepts_a_complete_backend() {
        let root = tempfile::tempdir().unwrap();
        let config = config(root.path());
        fs::create_dir_all(root.path().join("service/transport")).unwrap();
        fs::write(
            root.path().join("main.service.py"),
            "parser.add_argument('--shm-name')",
        )
        .unwrap();
        fs::write(root.path().join("service/app.py"), "BAAS_SHM_NAME").unwrap();
        for name in ["shm_native", "shm_budget", "shm_endpoint", "shm_server"] {
            fs::write(root.path().join(format!("service/transport/{name}.py")), "").unwrap();
        }
        #[cfg(target_os = "linux")]
        {
            let error = validate_backend_shm_support(&config).unwrap_err().message();
            assert!(error.contains("does not support Linux shared-memory"));
            fs::write(
                root.path().join("service/transport/shm_native.py"),
                "class _PosixSharedMemorySession: pass",
            )
            .unwrap();
        }
        validate_backend_shm_support(&config).unwrap();
        #[cfg(target_os = "macos")]
        {
            let native = root.path().join("service/transport/shm_native.py");
            let adapter = root.path().join("service/transport/shm_macos.py");
            assert_eq!(fs::read_to_string(&native).unwrap(), "");
            assert!(!adapter.exists());
            let legacy = launch_backend_shm_command(&config, 8190, "example");
            assert!(legacy.args[0].ends_with("launch_shm.py"));
            assert!(Path::new(&legacy.args[0]).is_file());
            assert!(legacy.args[1].ends_with("main.service.py"));

            // An upgrade supplies its own peer. Never overwrite its dispatch or adapter.
            fs::write(&native, "# upstream dispatch").unwrap();
            fs::write(&adapter, "# upstream peer").unwrap();
            validate_backend_shm_support(&config).unwrap();
            let current = launch_backend_shm_command(&config, 8190, "example");
            assert!(current.args[0].ends_with("main.service.py"));
            assert_eq!(fs::read_to_string(&native).unwrap(), "# upstream dispatch");
            assert_eq!(fs::read_to_string(&adapter).unwrap(), "# upstream peer");
        }
        fs::remove_file(root.path().join("service/transport/shm_server.py")).unwrap();
        assert!(
            validate_backend_shm_support(&config)
                .unwrap_err()
                .message()
                .contains("shm_server.py")
        );
    }

    /// Handles the existing uv and python skip prepare ranking and downloads workflow.
    #[test]
    fn existing_uv_and_python_skip_prepare_ranking_and_downloads() {
        let root = tempfile::tempdir().unwrap();
        let config = config(root.path());
        let uv = uv_executable(&config);
        let python = venv_python(&config);
        fs::create_dir_all(uv.parent().unwrap()).unwrap();
        fs::create_dir_all(python.parent().unwrap()).unwrap();
        fs::write(&uv, "uv").unwrap();
        fs::write(&python, "python").unwrap();
        let runner = MockRunner::default();
        let commands = Arc::clone(&runner.commands);
        let manager = EnvironmentManager::new(runner, EmptyDownloader);

        manager
            .prepare_with_ranking(&config, Some(root.path()), &crate::NoopOutput)
            .unwrap();

        assert!(commands.lock().unwrap().is_empty());
    }

    /// Handles the uv commands include cache and virtual env workflow.
    #[test]
    fn uv_commands_include_cache_and_virtual_env() {
        let root = tempfile::tempdir().unwrap();
        let config = config(root.path());
        let compile = uv_compile_command(&config, &root.path().join("requirements.txt"));
        let sync = uv_sync_command(&config);
        let clean = uv_cache_clean_command(&config);

        assert!(compile.env.iter().any(|(key, _)| key == "UV_CACHE_DIR"));
        assert!(!compile.args.contains(&"--no-progress".to_string()));
        assert!(sync.env.iter().any(|(key, _)| key == "VIRTUAL_ENV"));
        assert!(!sync.args.contains(&"--no-progress".to_string()));
        assert!(sync.args.contains(&"sync".to_string()));
        assert!(
            sync.args
                .windows(2)
                .any(|args| args == ["--link-mode", "hardlink"])
        );
        assert!(clean.args.contains(&"--no-progress".to_string()));
        assert!(clean.args.windows(2).any(|args| args == ["cache", "clean"]));
        assert_eq!(clean.args[1], "--cache-dir");
    }

    /// Handles the command spec appends serial commands workflow.
    #[test]
    fn command_spec_appends_serial_commands() {
        let command = CommandSpec::new("first")
            .arg("one")
            .after(CommandSpec::new("second").arg("two"))
            .after(CommandSpec::new("third").after(CommandSpec::new("fourth")));

        let sequence = command.command_sequence();

        assert_eq!(sequence.len(), 4);
        assert_eq!(sequence[0].program, PathBuf::from("first"));
        assert_eq!(sequence[0].args, ["one"]);
        assert_eq!(sequence[1].program, PathBuf::from("second"));
        assert_eq!(sequence[2].program, PathBuf::from("third"));
        assert_eq!(sequence[3].program, PathBuf::from("fourth"));
        assert!(sequence.iter().all(|command| command.after.is_empty()));
    }

    /// Handles the requirements compile cache tracks requirements index and lock workflow.
    #[test]
    fn requirements_compile_cache_tracks_requirements_index_and_lock() {
        let root = tempfile::tempdir().unwrap();
        let config = config(root.path());
        fs::create_dir_all(config.baas_root()).unwrap();
        let requirements = config.baas_root().join("requirements.txt");
        let lock = requirements_lock_path(&config);
        fs::write(&requirements, "a==1\n").unwrap();
        fs::write(&lock, "lock-a").unwrap();

        assert!(
            !requirements_compile_cached(&config, &requirements, "https://pypi.example/simple")
                .unwrap()
        );
        save_requirements_cache(&config, &requirements, "https://pypi.example/simple").unwrap();
        assert!(
            requirements_compile_cached(&config, &requirements, "https://pypi.example/simple")
                .unwrap()
        );
        fs::write(&requirements, "a==2\n").unwrap();
        assert!(
            !requirements_compile_cached(&config, &requirements, "https://pypi.example/simple")
                .unwrap()
        );
    }

    #[test]
    fn dependency_sync_cleans_only_cache_and_reuses_requirements_cache() {
        struct LockfileRunner {
            commands: Arc<Mutex<Vec<CommandSpec>>>,
        }

        impl ProcessRunner for LockfileRunner {
            fn run<O: OutputSink + ?Sized>(
                &self,
                command: &CommandSpec,
                _output: &O,
            ) -> UpdaterResult<()> {
                self.commands.lock().unwrap().push(command.clone());
                if let Some(index) = command.args.iter().position(|arg| arg == "-o") {
                    fs::write(&command.args[index + 1], "package==1\n")?;
                }
                if command.args.iter().any(|arg| arg == "clean") {
                    // Simulate UV's scoped cleanup, including its persistent lock.
                    let cache = &command.args[2];
                    fs::remove_dir_all(cache)?;
                    fs::create_dir_all(cache)?;
                    fs::write(Path::new(cache).join(".lock"), "")?;
                }
                Ok(())
            }
        }

        let root = tempfile::tempdir().unwrap();
        let config = config(root.path());
        let requirements = config.baas_root().join("requirements.txt");
        fs::write(&requirements, "package==1\n").unwrap();
        let wheel = uv_cache_dir(&config).join("cached-wheel");
        fs::create_dir_all(wheel.parent().unwrap()).unwrap();
        fs::write(&wheel, "reusable wheel").unwrap();
        let installed = root.path().join(".venv/lib/package.py");
        fs::create_dir_all(installed.parent().unwrap()).unwrap();
        fs::hard_link(&wheel, &installed).unwrap();
        let user_config = root.path().join("config/account.json");
        fs::create_dir_all(user_config.parent().unwrap()).unwrap();
        fs::write(&user_config, "keep user configuration").unwrap();
        let python = uv_python_install_dir(&config).join("interpreter");
        fs::create_dir_all(python.parent().unwrap()).unwrap();
        fs::write(&python, "keep managed Python").unwrap();
        let ranking_dir = root.path().join("ranking");
        let urls = environment_source_urls(EnvironmentSourceKind::Pypi, &config).unwrap();
        let mut ranking = SourceRanking::from_urls(&urls);
        ranking.promote_success(&urls[0]);
        save_ranking(&ranking_dir.join("pypi.json"), &ranking).unwrap();
        let commands = Arc::new(Mutex::new(Vec::new()));
        let manager = EnvironmentManager::new(
            LockfileRunner {
                commands: Arc::clone(&commands),
            },
            EmptyDownloader,
        );

        manager
            .sync_dependencies_with_ranking(&config, Some(&ranking_dir), &crate::NoopOutput)
            .unwrap();
        assert_eq!(commands.lock().unwrap().len(), 3);
        assert!(!wheel.exists());
        assert_eq!(fs::read_to_string(&installed).unwrap(), "reusable wheel");
        assert_eq!(
            fs::read_to_string(&user_config).unwrap(),
            "keep user configuration"
        );
        assert_eq!(fs::read_to_string(&python).unwrap(), "keep managed Python");
        assert!(requirements_compile_cached(&config, &requirements, &urls[0]).unwrap());

        manager
            .sync_dependencies_with_ranking(&config, Some(&ranking_dir), &crate::NoopOutput)
            .unwrap();
        assert_eq!(
            commands.lock().unwrap().len(),
            3,
            "empty cache needs no process"
        );
        fs::write(&wheel, "older retained download").unwrap();
        manager
            .sync_dependencies_with_ranking(&config, Some(&ranking_dir), &crate::NoopOutput)
            .unwrap();
        assert_eq!(
            commands.lock().unwrap().len(),
            4,
            "cache hit still cleans retained artifacts"
        );
        assert!(!wheel.exists());
        assert_eq!(fs::read_to_string(&installed).unwrap(), "reusable wheel");
    }

    #[test]
    fn cache_cleanup_failure_is_nonfatal_but_cancellation_is_preserved() {
        let root = tempfile::tempdir().unwrap();
        let config = config(root.path());
        let wheel = uv_cache_dir(&config).join("diagnostic-wheel");
        fs::create_dir_all(wheel.parent().unwrap()).unwrap();
        fs::write(&wheel, "keep on maintenance failure").unwrap();
        assert!(
            !cleanup_uv_cache_after_sync(&config, &crate::NoopOutput, |_| {
                Err(UpdaterError::Environment("cache busy".to_string()))
            })
            .unwrap()
        );
        assert!(wheel.exists());
        assert!(matches!(
            cleanup_uv_cache_after_sync(&config, &crate::NoopOutput, |_| {
                Err(UpdaterError::Cancelled)
            }),
            Err(UpdaterError::Cancelled)
        ));
        assert!(wheel.exists());
    }

    #[test]
    fn invalid_install_does_not_run_cache_cleanup() {
        let root = tempfile::tempdir().unwrap();
        let config = config(root.path());
        let wheel = uv_cache_dir(&config).join("diagnostic-wheel");
        fs::create_dir_all(wheel.parent().unwrap()).unwrap();
        fs::write(&wheel, "retain failure evidence").unwrap();
        let runner = MockRunner::default();
        let commands = Arc::clone(&runner.commands);
        assert!(
            EnvironmentManager::new(runner, EmptyDownloader)
                .sync_dependencies(&config, &crate::NoopOutput)
                .is_err()
        );
        assert!(commands.lock().unwrap().is_empty());
        assert!(wheel.exists());
    }

    #[test]
    fn cleanup_does_not_use_external_toolkit_cache() {
        let root = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let mut config = config(root.path());
        config.paths.toolkit_path = outside.path().to_string_lossy().into_owned();
        let cache = uv_cache_dir(&config);
        fs::create_dir_all(&cache).unwrap();
        fs::write(cache.join("shared-wheel"), "external cache").unwrap();
        assert!(
            !cleanup_uv_cache_after_sync(&config, &crate::NoopOutput, |_| panic!(
                "external cache must be retained"
            ))
            .unwrap()
        );
        assert!(cache.join("shared-wheel").exists());
    }

    #[test]
    fn cleanup_does_not_remove_cache_overlapping_the_virtual_environment() {
        let root = tempfile::tempdir().unwrap();
        let mut config = config(root.path());
        config.paths.toolkit_path = ".venv".to_string();
        let cache = uv_cache_dir(&config);
        fs::create_dir_all(&cache).unwrap();
        fs::write(cache.join("installed-file"), "keep installed Python").unwrap();
        assert!(
            !cleanup_uv_cache_after_sync(&config, &crate::NoopOutput, |_| panic!(
                "cache overlaps venv"
            ))
            .unwrap()
        );
        assert!(cache.join("installed-file").exists());
    }

    #[cfg(unix)]
    #[test]
    fn cleanup_retains_symlinked_cache_and_legacy_cache_dependent_venv() {
        use std::os::unix::fs::symlink;
        let root = tempfile::tempdir().unwrap();
        let config = config(root.path());
        let cache = uv_cache_dir(&config);
        fs::create_dir_all(&cache).unwrap();
        let wheel = cache.join("wheel");
        fs::write(&wheel, "installed source").unwrap();
        let package = root.path().join(".venv/lib/package.py");
        fs::create_dir_all(package.parent().unwrap()).unwrap();
        symlink(&wheel, &package).unwrap();
        assert!(
            !cleanup_uv_cache_after_sync(&config, &crate::NoopOutput, |_| panic!(
                "legacy symlink packages depend on cache"
            ))
            .unwrap()
        );
        assert_eq!(fs::read_to_string(&package).unwrap(), "installed source");
        fs::remove_file(&package).unwrap();
        let shared_packages = tempfile::tempdir().unwrap();
        symlink(&wheel, shared_packages.path().join("shared-package.py")).unwrap();
        let shared_link = root.path().join(".venv/lib/shared");
        symlink(shared_packages.path(), &shared_link).unwrap();
        assert!(
            !cleanup_uv_cache_after_sync(&config, &crate::NoopOutput, |_| panic!(
                "external package directory cannot be verified"
            ))
            .unwrap()
        );
        assert!(wheel.exists());
        fs::remove_file(&shared_link).unwrap();
        let internal_link = root.path().join(".venv/lib64");
        symlink(root.path().join(".venv/lib"), &internal_link).unwrap();
        assert!(checked_uv_cache_clean_command(&config).unwrap().is_some());
        fs::remove_file(internal_link).unwrap();
        fs::remove_file(&wheel).unwrap();
        fs::remove_dir(&cache).unwrap();
        let outside = tempfile::tempdir().unwrap();
        fs::write(outside.path().join("shared-wheel"), "shared").unwrap();
        symlink(outside.path(), &cache).unwrap();
        assert!(
            !cleanup_uv_cache_after_sync(&config, &crate::NoopOutput, |_| panic!(
                "symlinked cache must be retained"
            ))
            .unwrap()
        );
        assert!(outside.path().join("shared-wheel").exists());
    }

    /// Handles the launch command uses custom runtime when configured workflow.
    #[test]
    fn portable_backend_launch_uses_an_absolute_service_entry() {
        let mut config = UpdaterConfig::default();
        config.paths.baas_root_path = ".".into();
        let command = launch_backend_command(&config, 8190);
        let entry = Path::new(&command.args[0]);
        assert!(entry.is_absolute());
        assert_eq!(entry, std::env::current_dir().unwrap().join("main.service.py"));
    }

    #[test]
    fn launch_command_uses_custom_runtime_when_configured() {
        let root = tempfile::tempdir().unwrap();
        let mut config = config(root.path());
        config.python.runtime_path = "python-custom".to_string();

        let command = launch_backend_command(&config, 48888);

        assert_eq!(command.program, PathBuf::from("python-custom"));
        assert!(command.detached);
        assert_eq!(
            command.detached_pid_file.as_deref(),
            Some(backend_pid_path(&config).as_path())
        );
        assert!(command.args.contains(&"--host".to_string()));
        assert!(command.args.contains(&"127.0.0.1".to_string()));
        assert!(command.args.contains(&"--port".to_string()));
        assert!(command.args.contains(&"48888".to_string()));
    }

    /// Handles the environment source urls include uv archive and pypi config workflow.
    #[test]
    fn environment_source_urls_include_uv_archive_and_pypi_config() {
        let root = tempfile::tempdir().unwrap();
        let mut config = config(root.path());
        config.general.source_list = vec!["https://fast.example/simple".to_string()];

        let uv_urls = environment_source_urls(EnvironmentSourceKind::Uv, &config).unwrap();
        let pypi_urls = environment_source_urls(EnvironmentSourceKind::Pypi, &config).unwrap();

        let archive = uv_archive_name_for(std::env::consts::OS, std::env::consts::ARCH).unwrap();
        assert!(
            uv_urls
                .iter()
                .all(|url| url.ends_with(&format!("/{archive}")))
        );
        for mirror in [
            "https://cnb.cool/kiramei/baas-tauri/-/releases/download/uv-down/",
            "https://gitcode.com/Kiramei/baas-tauri/releases/download/uv-down/",
        ] {
            assert!(uv_urls.contains(&format!("{mirror}{archive}")), "{mirror}");
        }
        assert!(uv_urls.iter().all(|url| !url.contains("gitee.com")));
        assert_eq!(pypi_urls, ["https://fast.example/simple"]);
    }

    #[test]
    fn uv_replaces_gitee_cache_and_falls_back_between_new_mirrors() {
        let root = tempfile::tempdir().unwrap();
        let config = config(root.path());
        let ranking_dir = root.path().join("ranking");
        let ranking_path = ranking_dir.join("uv.json");
        let archive = uv_archive_name_for(std::env::consts::OS, std::env::consts::ARCH).unwrap();
        let old_url = format!(
            "https://gitee.com/kiramei/blue_archive_auto_script_assets/releases/download/UVDownload/{archive}"
        );
        let mut stale = SourceRanking::from_urls(std::slice::from_ref(&old_url));
        stale.promote_success(&old_url);
        save_ranking(&ranking_path, &stale).unwrap();

        let sources = environment_source_urls(EnvironmentSourceKind::Uv, &config).unwrap();
        let cnb = sources
            .iter()
            .find(|url| url.starts_with("https://cnb.cool/"))
            .unwrap()
            .clone();
        let gitcode = sources
            .iter()
            .find(|url| url.starts_with("https://gitcode.com/"))
            .unwrap()
            .clone();

        // A cached Gitee winner is discarded when the configured source set changes.
        let (selected, ()) = with_environment_source_failover(
            EnvironmentSourceKind::Uv,
            &config,
            Some(&ranking_dir),
            &Probe {
                ok: vec![cnb.clone()],
            },
            &crate::NoopOutput,
            |url| {
                assert_eq!(url, cnb);
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(selected, cnb);

        // A previously successful CNB source can fail at download time; retry GitCode.
        let mut attempted = Vec::new();
        let (selected, ()) = with_environment_source_failover(
            EnvironmentSourceKind::Uv,
            &config,
            Some(&ranking_dir),
            &Probe {
                ok: vec![gitcode.clone()],
            },
            &crate::NoopOutput,
            |url| {
                attempted.push(url.to_string());
                if url == cnb {
                    Err(UpdaterError::Network("download failed".to_string()))
                } else {
                    Ok(())
                }
            },
        )
        .unwrap();
        assert_eq!(attempted, vec![cnb, gitcode.clone()]);
        assert_eq!(selected, gitcode);
        let stored = load_environment_ranking(Some(&ranking_path), &sources)
            .unwrap()
            .unwrap();
        assert_eq!(stored.preferred_url.as_deref(), Some(selected.as_str()));
        assert!(
            stored
                .sources
                .iter()
                .all(|source| !source.url.contains("gitee.com"))
        );
    }

    /// The mirror URL must be the upstream used by uv's standalone Python catalog.
    #[test]
    fn cpython_sources_and_probes_target_the_uv_upstream() {
        let root = tempfile::tempdir().unwrap();
        let config = config(root.path());
        let sources = environment_source_urls(EnvironmentSourceKind::Cpython, &config).unwrap();
        let upstream = "https://github.com/astral-sh/python-build-standalone/releases/download";
        assert_eq!(sources.first().map(String::as_str), Some(upstream));
        assert!(sources.iter().all(|source| {
            source.ends_with(upstream) || CPYTHON_MACOS_ARM64_MIRRORS.contains(&source.as_str())
        }));
        let probes = environment_source_probe_urls(EnvironmentSourceKind::Cpython, &sources);
        assert!(probes.iter().all(|(source, probe)| {
            source.ends_with("/releases/download")
                && source.strip_suffix("/download") == Some(probe.as_str())
        }));
        let command = uv_python_install_command(&config);
        assert_eq!(
            command
                .env
                .iter()
                .find(|(key, _)| key == "UV_PYTHON_INSTALL_MIRROR")
                .map(|(_, value)| value.as_str()),
            Some(upstream)
        );
    }

    #[test]
    fn project_cpython_mirror_is_only_offered_for_default_apple_silicon_python() {
        let apple_default = cpython_sources_for_platform("3.9.0", "macos", "aarch64");
        let apple_family = cpython_sources_for_platform("3.9", "macos", "aarch64");
        for mirror in [
            "https://github.com/Kiramei/baas-tauri/releases/download",
            "https://cnb.cool/kiramei/baas-tauri/-/releases/download",
            "https://gitcode.com/Kiramei/baas-tauri/releases/download",
        ] {
            assert!(apple_default.iter().any(|url| url == mirror), "{mirror}");
        }
        assert!(apple_default.iter().all(|url| !url.contains("gitee.com")));
        assert_eq!(apple_default, apple_family);
        assert_eq!(
            apple_default,
            cpython_sources_for_platform("3.9.25", "macos", "aarch64")
        );
        for (version, os, arch) in [
            ("3.9.0", "macos", "x86_64"),
            ("3.9.0", "windows", "x86_64"),
            ("3.9.0", "linux", "x86_64"),
            ("3.9.0", "linux", "aarch64"),
            ("3.11.0", "macos", "aarch64"),
        ] {
            let sources = cpython_sources_for_platform(version, os, arch);
            assert!(
                !sources
                    .iter()
                    .any(|url| CPYTHON_MACOS_ARM64_MIRRORS.contains(&url.as_str()))
            );
            assert_eq!(sources[0], CPYTHON_HEAD.main);
            assert_eq!(sources.len(), 1 + CPYTHON_HEAD.proxy.len());
        }
    }

    #[test]
    fn project_cpython_mirror_failure_falls_back_to_official_source() {
        let sources = cpython_sources_for_platform("3.9.0", "macos", "aarch64");
        let probes = environment_source_probe_urls(EnvironmentSourceKind::Cpython, &sources);
        let mut selector = SourceSelector::load(None, &sources).unwrap();
        let project = selector
            .next_source(
                &probes,
                &Probe {
                    ok: vec![cpython_probe_url(CPYTHON_MACOS_ARM64_MIRRORS[0])],
                },
                &crate::NoopOutput,
                "cpython",
            )
            .unwrap();
        assert_eq!(project, CPYTHON_MACOS_ARM64_MIRRORS[0]);
        selector.mark_failed(&project).unwrap();

        let official = selector
            .next_source(
                &probes,
                &Probe {
                    ok: vec![cpython_probe_url(CPYTHON_HEAD.main)],
                },
                &crate::NoopOutput,
                "cpython",
            )
            .unwrap();
        assert_eq!(official, CPYTHON_HEAD.main);
        selector.mark_succeeded(&official).unwrap();
    }

    #[test]
    fn apple_silicon_python_can_fail_over_between_project_mirrors() {
        let sources = cpython_sources_for_platform("3.9.0", "macos", "aarch64");
        let probes = environment_source_probe_urls(EnvironmentSourceKind::Cpython, &sources);
        let cnb = "https://cnb.cool/kiramei/baas-tauri/-/releases/download";
        let gitcode = "https://gitcode.com/Kiramei/baas-tauri/releases/download";
        let mut selector = SourceSelector::load(None, &sources).unwrap();
        let selected = selector
            .next_source(
                &probes,
                &Probe {
                    ok: vec![cpython_probe_url(cnb)],
                },
                &crate::NoopOutput,
                "cpython",
            )
            .unwrap();
        assert_eq!(selected, cnb);
        selector.mark_failed(&selected).unwrap();
        let fallback = selector
            .next_source(
                &probes,
                &Probe {
                    ok: vec![cpython_probe_url(gitcode)],
                },
                &crate::NoopOutput,
                "cpython",
            )
            .unwrap();
        assert_eq!(fallback, gitcode);
    }

    #[test]
    fn gitcode_python_archive_is_verified_staged_and_removed_after_install() {
        struct FixtureDownloader;
        impl AssetDownloader for FixtureDownloader {
            fn download<O: OutputSink + ?Sized>(
                &self,
                url: &str,
                _output: &O,
            ) -> UpdaterResult<Vec<u8>> {
                assert_eq!(
                    url,
                    "https://gitcode.com/Kiramei/baas-tauri/releases/download/20251031/cpython-3.9.25%2B20251031-aarch64-apple-darwin-install_only_stripped.tar.gz"
                );
                Ok(b"test archive".to_vec())
            }
        }
        let expected: String = Sha256::digest(b"test archive")
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        let staged_dir = with_verified_cpython_archive(
            CPYTHON_GITCODE_MIRROR,
            &FixtureDownloader,
            &crate::NoopOutput,
            &|| false,
            &expected,
            |mirror| {
                let staged = reqwest::Url::parse(mirror).unwrap().to_file_path().unwrap();
                assert_eq!(
                    fs::read(
                        staged
                            .join(GITCODE_PYTHON_RELEASE)
                            .join(GITCODE_PYTHON_ARCHIVE)
                    )
                    .unwrap(),
                    b"test archive"
                );
                Ok(staged)
            },
        )
        .unwrap();
        assert!(!staged_dir.exists());

        let mut staged_on_error = None;
        let error = with_verified_cpython_archive(
            CPYTHON_GITCODE_MIRROR,
            &FixtureDownloader,
            &crate::NoopOutput,
            &|| false,
            &expected,
            |mirror| {
                staged_on_error =
                    Some(reqwest::Url::parse(mirror).unwrap().to_file_path().unwrap());
                Err::<(), _>(UpdaterError::Environment("uv failed".to_string()))
            },
        )
        .unwrap_err();
        assert!(error.message().contains("uv failed"));
        assert!(!staged_on_error.unwrap().exists());
    }

    #[test]
    fn gitcode_python_archive_rejects_corruption_and_cancellation_before_install() {
        struct FixtureDownloader;
        impl AssetDownloader for FixtureDownloader {
            fn download<O: OutputSink + ?Sized>(
                &self,
                _url: &str,
                _output: &O,
            ) -> UpdaterResult<Vec<u8>> {
                Ok(b"not the official archive".to_vec())
            }
        }
        let mut ran_install = false;
        let error = with_cpython_install_mirror(
            CPYTHON_GITCODE_MIRROR,
            &FixtureDownloader,
            &crate::NoopOutput,
            &|| false,
            |_| {
                ran_install = true;
                Ok(())
            },
        )
        .unwrap_err();
        assert!(error.message().contains("SHA-256"));
        assert!(!ran_install);

        let error = with_cpython_install_mirror(
            CPYTHON_GITCODE_MIRROR,
            &EmptyDownloader,
            &crate::NoopOutput,
            &|| true,
            |_| {
                ran_install = true;
                Ok(())
            },
        )
        .unwrap_err();
        assert!(matches!(error, UpdaterError::Cancelled));
        assert!(!ran_install);

        struct CancellingDownloader<'a>(&'a std::sync::atomic::AtomicBool);
        impl AssetDownloader for CancellingDownloader<'_> {
            fn download<O: OutputSink + ?Sized>(
                &self,
                _url: &str,
                _output: &O,
            ) -> UpdaterResult<Vec<u8>> {
                self.0.store(true, std::sync::atomic::Ordering::Relaxed);
                Ok(b"interrupted".to_vec())
            }
        }
        let cancelled = std::sync::atomic::AtomicBool::new(false);
        let error = with_cpython_install_mirror(
            CPYTHON_GITCODE_MIRROR,
            &CancellingDownloader(&cancelled),
            &crate::NoopOutput,
            &|| cancelled.load(std::sync::atomic::Ordering::Relaxed),
            |_| {
                ran_install = true;
                Ok(())
            },
        )
        .unwrap_err();
        assert!(matches!(error, UpdaterError::Cancelled));
        assert!(!ran_install);

        let passed_through = with_cpython_install_mirror(
            CPYTHON_HEAD.main,
            &EmptyDownloader,
            &crate::NoopOutput,
            &|| false,
            |mirror| Ok(mirror.to_string()),
        )
        .unwrap();
        assert_eq!(passed_through, CPYTHON_HEAD.main);
    }

    #[test]
    fn stale_cpython_mirror_cache_is_replaced_after_successful_install() {
        let root = tempfile::tempdir().unwrap();
        let config = config(root.path());
        let ranking_dir = root.path().join("ranking");
        let ranking_path = ranking_dir.join("cpython.json");
        let old_url = "https://github.com/Kiramei/baas-tauri/releases/download/".to_string();
        let mut stale = SourceRanking::from_urls(std::slice::from_ref(&old_url));
        stale.promote_success(&old_url);
        save_ranking(&ranking_path, &stale).unwrap();

        let sources = environment_source_urls(EnvironmentSourceKind::Cpython, &config).unwrap();
        let official = sources[0].clone();
        let probe_url = cpython_probe_url(&official);
        let (selected, ()) = with_environment_source_failover(
            EnvironmentSourceKind::Cpython,
            &config,
            Some(&ranking_dir),
            &Probe {
                ok: vec![probe_url],
            },
            &crate::NoopOutput,
            |url| {
                assert_eq!(url, official);
                Ok(())
            },
        )
        .unwrap();

        assert_eq!(selected, sources[0]);
        let stored = load_environment_ranking(Some(&ranking_path), &sources)
            .unwrap()
            .unwrap();
        assert_eq!(stored.preferred_url.as_deref(), Some(selected.as_str()));
        assert!(!stored.sources.iter().any(|source| source.url == old_url));
    }

    /// Handles the ranked environment source persists and reuses fast source workflow.
    #[test]
    fn ranked_environment_source_persists_and_reuses_fast_source() {
        let root = tempfile::tempdir().unwrap();
        let ranking = tempfile::tempdir().unwrap();
        let mut config = config(root.path());
        config.general.source_list = vec![
            "https://slow.example/simple".to_string(),
            "https://fast.example/simple".to_string(),
        ];

        let selected = ranked_environment_source(
            EnvironmentSourceKind::Pypi,
            &config,
            Some(ranking.path()),
            &Probe {
                ok: config.general.source_list.clone(),
            },
        )
        .unwrap();

        assert_eq!(selected, "https://fast.example/simple");
        assert!(ranking.path().join("pypi.json").exists());
    }

    /// A source is persisted only after its real operation succeeds; a failed
    /// operation disables it and races the remaining sources immediately.
    #[test]
    fn environment_operation_failure_switches_and_persists_source() {
        #[derive(Clone)]
        struct TimedProbe;

        impl SourceProbe for TimedProbe {
            fn measure(&self, url: &str) -> UpdaterResult<Duration> {
                let delay = if url.contains("bad") { 1 } else { 30 };
                std::thread::sleep(Duration::from_millis(delay));
                Ok(Duration::from_millis(delay))
            }
        }

        let root = tempfile::tempdir().unwrap();
        let ranking = tempfile::tempdir().unwrap();
        let mut config = config(root.path());
        config.general.source_list = vec![
            "https://bad.example/simple".to_string(),
            "https://good.example/simple".to_string(),
        ];
        let calls = Arc::new(Mutex::new(Vec::new()));
        let operation_calls = Arc::clone(&calls);

        let (selected, ()) = with_environment_source_failover(
            EnvironmentSourceKind::Pypi,
            &config,
            Some(ranking.path()),
            &TimedProbe,
            &crate::NoopOutput,
            move |url| {
                operation_calls.lock().unwrap().push(url.to_string());
                if url.contains("bad") {
                    Err(UpdaterError::Network("download failed".to_string()))
                } else {
                    Ok(())
                }
            },
        )
        .unwrap();

        assert_eq!(selected, "https://good.example/simple");
        assert_eq!(
            *calls.lock().unwrap(),
            vec![
                "https://bad.example/simple".to_string(),
                "https://good.example/simple".to_string(),
            ]
        );
        let persisted = load_environment_ranking(
            Some(&ranking.path().join("pypi.json")),
            &config.general.source_list,
        )
        .unwrap()
        .unwrap();
        assert_eq!(persisted.active_sources()[0].url, selected);
    }

    #[test]
    fn interpreter_failure_is_local_and_preserves_cancellation() {
        assert_eq!(local_python_error(UpdaterError::Cancelled), UpdaterError::Cancelled);
        let failure = local_python_error(UpdaterError::Environment("exit 1".into()));
        assert_eq!(failure.code(), "local");
        assert!(failure.message().contains("PYTHONHOME"));
    }

    #[test]
    fn local_or_cancelled_operation_does_not_retry_or_demote_source() {
        assert!(matches!(
            pip_failure("connection timed out", "1"),
            UpdaterError::Environment(_)
        ));
        for failure in [
            UpdaterError::Cancelled,
            pip_failure("ModuleNotFoundError: No module named 'encodings'", "1"),
            pip_failure("The package `cryptography` requires Python >=3.8, !=3.9.0, !=3.9.1, but `3.9.0` is installed", "1"),
            pip_failure("No space left on device", "1"),
            UpdaterError::Config("invalid requirements cache".into()),
        ] {
            check_no_demotion(failure);
        }
    }

    fn check_no_demotion(failure: UpdaterError) {
        let root = tempfile::tempdir().unwrap();
        let mut config = config(root.path());
        config.general.source_list = vec!["https://local-fixture.invalid/simple".to_string()];
        let path = root.path().join("pypi.json");
        let mut ranking = SourceRanking::from_urls(&config.general.source_list);
        ranking.promote_success(&config.general.source_list[0]);
        save_ranking(&path, &ranking).unwrap();
        let before = fs::read(&path).unwrap();
        let mut calls = 0;
        let result: UpdaterResult<(String, ())> = with_environment_source_failover(
            EnvironmentSourceKind::Pypi,
            &config,
            Some(root.path()),
            &Probe { ok: Vec::new() },
            &crate::NoopOutput,
            |_| {
                calls += 1;
                Err(failure.clone())
            },
        );
        assert_eq!(result, Err(failure));
        assert_eq!(calls, 1);
        assert_eq!(fs::read(&path).unwrap(), before);
    }

    /// Handles the ranked environment source errors after three all failed cycles workflow.
    #[test]
    fn ranked_environment_source_errors_after_three_all_failed_cycles() {
        let root = tempfile::tempdir().unwrap();
        let ranking = tempfile::tempdir().unwrap();
        let mut config = config(root.path());
        config.general.source_list = vec!["https://down.example/simple".to_string()];

        for _ in 0..2 {
            assert!(
                ranked_environment_source(
                    EnvironmentSourceKind::Pypi,
                    &config,
                    Some(ranking.path()),
                    &Probe { ok: Vec::new() },
                )
                .is_err()
            );
        }
        let error = ranked_environment_source(
            EnvironmentSourceKind::Pypi,
            &config,
            Some(ranking.path()),
            &Probe { ok: Vec::new() },
        )
        .unwrap_err();

        assert!(error.message().contains("three consecutive"));
    }
}
