use crate::client_version::display_version;
use crate::pipe_commands::BackendPipeManager;
use crate::shm_commands::BackendShmManager;
use crate::system_logs::system_log;
use baas_shortcut::{
    apply_shortcut_bindings, ShortcutBindingRequest, ShortcutRegistrationReport, ShortcutRegistry,
};
use baas_term::types::{RendererEvent, SessionMetadata};
use baas_updater::{
    app::{TerminalSnapshot, UpdaterTermManager, WorkflowAbortReport, WorkflowAbortRequest},
    backend_source::{git_sources, installed_version, BackendSource},
    config::{BackendTransport, ConfigManager, UpdaterConfig},
    environ::{
        backend_pid_path, backend_service_path, launch_backend_command, launch_backend_pipe_command,
        launch_backend_shm_command, validate_backend_shm_support, HttpSourceProbe,
    },
    legacy_ui::{self, LegacyAppearance},
    repo::{
        git_cli_executable, git_http_branch_sha, repository_branch, GitExecutor, RealGitExecutor,
        SourceSelector,
    },
    workflow::{wait_for_backend_ready, SpawnedBackend, BACKEND_READY_TIMEOUT},
    BackendUpdateMode, GitBackend, RepositoryKind, UpdateChannel, UpdaterError, WorkflowOptions,
};
use chrono::Utc;
use crate::{mirrorc_credentials, mirrorc_validation::{validate, MirrorCValidateReport}};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    net::TcpListener,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{atomic::{AtomicBool, Ordering}, mpsc::Sender, Mutex},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tauri::{ipc::Channel, AppHandle, Manager, State, Webview};
use tauri_plugin_updater::UpdaterExt;
use tokio::{task::JoinSet, time};

const STORAGE_FILE_NAME: &str = ".app_storage.json";
const STORAGE_INSTALL_DIR_KEY: &str = "base_dir";
const SHA_TEST_TIMEOUT_SECONDS: f64 = 10.0;
const TAURI_UPDATE_ENDPOINTS: &[&str] = &[
    "https://cnb.cool/kiramei/baas-tauri/-/releases/download/updater/update-cnb.json",
    "https://gh-proxy.org/https://github.com/Kiramei/baas-tauri/releases/download/updater/update-proxy.json",
    "https://github.com/Kiramei/baas-tauri/releases/download/updater/update.json",
];

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "event", content = "data")]
pub enum ClientUpdateEvent {
    #[serde(rename_all = "camelCase")]
    Started {
        content_length: Option<u64>,
    },
    #[serde(rename_all = "camelCase")]
    Progress {
        chunk_length: usize,
    },
    Finished,
}

/// Frontend storage location. Portable installs keep this next to the
/// executable, normal installs keep Tauri's default app-data store.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StorageStartupState {
    pub store_path: PathBuf,
    pub storage_file_path: PathBuf,
    pub portable: bool,
}

/// Frontend startup snapshot for deciding whether to show the setup wizard or
/// immediately run the updater.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdaterStartupState {
    pub config_path: PathBuf,
    pub config: serde_json::Value,
    pub default_install_path: PathBuf,
    pub install_path: PathBuf,
    pub portable: bool,
    pub baas_root_exists_non_empty: bool,
    pub legacy_migration_available: bool,
    pub legacy_migration_pending: Option<LegacyAppearance>,
}

/// Partial configuration update request used by the setup wizard.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdaterConfigUpdateRequest {
    pub baas_root_path: Option<PathBuf>,
    pub mirrorc_cdk: Option<String>,
    pub channel: Option<String>,
    pub runtime_path: Option<String>,
    pub no_update: Option<bool>,
    pub git_backend: Option<String>,
    pub transport: Option<String>,
    pub backend_update_source: Option<String>,
}

/// MirrorC CDK validation request.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MirrorCValidateRequest {
    pub cdk: Option<String>,
    pub channel: Option<String>,
}

/// Terminal workflow start request.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdaterWorkflowRequest {
    pub install_path: Option<PathBuf>,
    pub launch: Option<bool>,
    pub legacy_migration: Option<bool>,
    #[serde(default)]
    pub backend_update: BackendUpdateMode,
}

/// Backend endpoint information emitted after a managed backend is ready.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackendReadyPayload {
    pub base_backend_addr: String,
    pub base_backend_port: u16,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdaterVersionCheckRequest {
    pub channel: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdaterVersionCheckReport {
    pub local: Option<String>,
    pub remote: Option<String>,
    pub update_available: bool,
    pub channel: String,
    pub method: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdaterShaTestRequest {
    pub channel: Option<String>,
    pub timeout: Option<f64>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdaterSingleShaTestRequest {
    pub channel: Option<String>,
    pub timeout: Option<f64>,
    pub method: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TauriClientUpdateRequest {
    pub current_version: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AndroidScrcpyVirtualDisplayRequest {
    pub serial: Option<String>,
    pub package_name: Option<String>,
    pub activity_name: Option<String>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub density: Option<u32>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AndroidScrcpyVirtualDisplayReport {
    pub serial: String,
    pub display_id: u32,
    pub package_name: String,
    pub activity_name: String,
    pub display_id_file: PathBuf,
    pub log: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AndroidScrcpyVirtualDisplayStatus {
    pub active: bool,
    pub serial: String,
    pub display_id: Option<u32>,
    pub display_id_file: PathBuf,
    pub setting: Option<String>,
    pub mode: String,
    pub log: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdaterShaTestReport {
    pub success: bool,
    pub name: String,
    pub order: i32,
    pub duration: f64,
    pub value: Option<String>,
    pub error: Option<String>,
}

/// Handles the shortcut apply bindings workflow.
#[tauri::command]
pub fn shortcut_apply_bindings(
    app: AppHandle,
    registry: State<'_, ShortcutRegistry>,
    bindings: Vec<ShortcutBindingRequest>,
) -> Result<ShortcutRegistrationReport, String> {
    system_log(
        "DEBUG",
        "shortcut",
        format!(
            "Shortcut bindings update requested count={}",
            bindings.len()
        ),
    );
    apply_shortcut_bindings(app, &registry, bindings)
}

/// Performs the open main devtools operation.
#[tauri::command]
pub fn open_main_devtools(webview: Webview) -> Result<(), String> {
    system_log(
        "WARNING",
        "devtools",
        format!("WebView DevTools requested label={}", webview.label()),
    );
    webview.open_devtools();
    Ok(())
}

#[tauri::command]
pub fn android_prepare_scrcpy_virtual_display(
    app: AppHandle,
    request: AndroidScrcpyVirtualDisplayRequest,
) -> Result<AndroidScrcpyVirtualDisplayReport, String> {
    system_log(
        "INFO",
        "android_display",
        format!(
            "Virtual display preparation requested serial={:?}",
            request.serial
        ),
    );
    let serial = normalized_adb_serial(request.serial.as_deref())?;
    let width = request.width.unwrap_or(1280);
    let height = request.height.unwrap_or(720);
    let density = request.density.unwrap_or(240);
    let activity_name = request
        .activity_name
        .unwrap_or_else(|| "com.yostar.sdk.bridge.YoStarUnityPlayerActivity".to_string());
    let mut log = Vec::new();

    adb_checked(
        &serial,
        &[
            "shell",
            "settings",
            "put",
            "global",
            "overlay_display_devices",
            &format!("{width}x{height}/{density}"),
        ],
        &mut log,
    )?;
    thread::sleep(Duration::from_secs(2));

    let display_dump = adb_output(
        &serial,
        &["shell", "dumpsys", "window", "displays"],
        &mut log,
    )?;
    let display_id = parse_overlay_display_id(&display_dump, width, height).ok_or_else(|| {
        format!("failed to find non-default Android display in dumpsys output:\n{display_dump}")
    })?;

    let package_name = match request.package_name {
        Some(package) if !package.trim().is_empty() => package,
        _ => resolve_blue_archive_package(&serial, &mut log)?,
    };

    adb_checked(
        &serial,
        &[
            "shell",
            "am",
            "start-activity",
            "--display",
            &display_id.to_string(),
            "-n",
            &format!("{package_name}/{activity_name}"),
        ],
        &mut log,
    )?;

    let manager = ensure_default_config(&app)?;
    let config_dir = manager.config.baas_root().join("config");
    fs::create_dir_all(&config_dir).map_err(|error| error.to_string())?;
    let display_id_file = config_dir.join("scrcpy_display_id.txt");
    fs::write(&display_id_file, display_id.to_string()).map_err(|error| error.to_string())?;
    std::env::set_var("BAAS_SCRCPY_DISPLAY_ID", display_id.to_string());
    std::env::set_var(
        "BAAS_SCRCPY_DISPLAY_ID_FILE",
        display_id_file.to_string_lossy().to_string(),
    );

    Ok(AndroidScrcpyVirtualDisplayReport {
        serial,
        display_id,
        package_name,
        activity_name,
        display_id_file,
        log,
    })
}

#[tauri::command]
pub fn android_cleanup_scrcpy_virtual_display(
    app: AppHandle,
    serial: Option<String>,
) -> Result<(), String> {
    system_log(
        "INFO",
        "android_display",
        format!("Virtual display cleanup requested serial={serial:?}"),
    );
    let serial = normalized_adb_serial(serial.as_deref())?;
    let mut log = Vec::new();
    let _ = adb_output(
        &serial,
        &["shell", "pkill", "-f", "com.genymobile.scrcpy.Server"],
        &mut log,
    );
    let _ = adb_output(
        &serial,
        &[
            "shell",
            "settings",
            "delete",
            "global",
            "overlay_display_devices",
        ],
        &mut log,
    );
    if let Ok(manager) = ensure_default_config(&app) {
        let _ = fs::remove_file(
            manager
                .config
                .baas_root()
                .join("config")
                .join("scrcpy_display_id.txt"),
        );
    }
    std::env::remove_var("BAAS_SCRCPY_DISPLAY_ID");
    std::env::remove_var("BAAS_SCRCPY_DISPLAY_ID_FILE");
    Ok(())
}

#[tauri::command]
pub fn android_scrcpy_virtual_display_status(
    app: AppHandle,
    serial: Option<String>,
) -> Result<AndroidScrcpyVirtualDisplayStatus, String> {
    system_log(
        "DEBUG",
        "android_display",
        format!("Virtual display status requested serial={serial:?}"),
    );
    let serial = normalized_adb_serial(serial.as_deref())?;
    let mut log = Vec::new();
    let manager = ensure_default_config(&app)?;
    let display_id_file = manager
        .config
        .baas_root()
        .join("config")
        .join("scrcpy_display_id.txt");
    let marker_display_id = fs::read_to_string(&display_id_file)
        .ok()
        .and_then(|value| value.trim().parse::<u32>().ok());
    let setting = adb_output(
        &serial,
        &[
            "shell",
            "settings",
            "get",
            "global",
            "overlay_display_devices",
        ],
        &mut log,
    )
    .map(|value| value.trim().to_string())?;
    let active =
        !setting.is_empty() && setting != "null" && !setting.eq_ignore_ascii_case("deleted");
    let display_dump = adb_output(
        &serial,
        &["shell", "dumpsys", "window", "displays"],
        &mut log,
    )
    .unwrap_or_default();
    let display_id = parse_overlay_display_id(&display_dump, 1280, 720).or(marker_display_id);
    if !active {
        let _ = fs::remove_file(&display_id_file);
    }
    Ok(AndroidScrcpyVirtualDisplayStatus {
        active,
        serial,
        display_id: if active { display_id } else { None },
        display_id_file,
        setting: if setting.is_empty() {
            None
        } else {
            Some(setting)
        },
        mode: "desktop-adb".to_string(),
        log,
    })
}

/// Android-only command placeholder retained so the shared desktop handler compiles.
#[tauri::command]
pub fn android_list_games() -> Result<serde_json::Value, String> {
    Err("Android game control is only available in the Android app".to_string())
}

/// Android-only command placeholder retained so the shared desktop handler compiles.
#[tauri::command]
pub fn android_launch_game(_request: serde_json::Value) -> Result<(), String> {
    Err("Android game control is only available in the Android app".to_string())
}

/// Android-only command placeholder retained so the shared desktop handler compiles.
#[tauri::command]
pub fn android_game_screenshot(_request: serde_json::Value) -> Result<serde_json::Value, String> {
    Err("Android game control is only available in the Android app".to_string())
}

/// Android-only command placeholder retained so the shared desktop handler compiles.
#[tauri::command]
pub fn android_game_preview(_request: serde_json::Value) -> Result<serde_json::Value, String> {
    Err("Android game control is only available in the Android app".to_string())
}

#[tauri::command]
pub fn android_game_stream_info() -> Result<serde_json::Value, String> {
    Err("Android game streaming is only available in the Android application".to_string())
}

#[tauri::command]
pub fn android_game_native_preview(
    _request: serde_json::Value,
) -> Result<serde_json::Value, String> {
    Err("Native game preview is only available in the Android app".to_string())
}

/// Android-only command placeholder retained so the shared desktop handler compiles.
#[tauri::command]
pub fn android_game_gesture(_request: serde_json::Value) -> Result<(), String> {
    Err("Android game control is only available in the Android app".to_string())
}

#[tauri::command]
pub fn android_game_fullscreen(_request: serde_json::Value) -> Result<serde_json::Value, String> {
    Err("Fullscreen game control is only available in the Android app".to_string())
}

/// Android-only command placeholder retained so the shared desktop handler compiles.
#[tauri::command]
pub fn android_game_resume_automation(_request: serde_json::Value) -> Result<serde_json::Value, String> {
    Err("Native game automation is only available in the Android app".to_string())
}

/// Android-only command placeholder retained so the shared desktop handler compiles.
#[tauri::command]
pub fn android_shizuku_status() -> Result<serde_json::Value, String> {
    Err("Shizuku is only available in the Android app".to_string())
}

/// Android-only command placeholder retained so the shared desktop handler compiles.
#[tauri::command]
pub fn android_request_shizuku_permission() -> Result<(), String> {
    Err("Shizuku is only available in the Android app".to_string())
}

/// Android-only command placeholder retained so the shared desktop handler compiles.
#[tauri::command]
pub fn android_open_shizuku() -> Result<(), String> {
    Err("Shizuku is only available in the Android app".to_string())
}

/// Android-only command placeholder retained so the shared desktop handler compiles.
#[tauri::command]
pub fn android_set_system_bars(_background_color: String, _dark_icons: bool) -> Result<(), String> {
    Err("Android system bars are only available in the Android app".to_string())
}

/// Simple path probe used by the setup page to recover from older configs
/// where the install root was lost but the frontend still has a cached path.
#[tauri::command]
pub fn updater_path_exists_non_empty(path: PathBuf) -> bool {
    system_log(
        "DEBUG",
        "storage",
        format!("Install path probe path={}", path.display()),
    );
    path_exists_non_empty(&path)
}

/// Performs the updater get storage state operation.
#[tauri::command]
pub fn updater_get_storage_state(app: AppHandle) -> Result<StorageStartupState, String> {
    system_log("DEBUG", "storage", "Frontend storage state requested");
    let portable = is_portable_install(&app);
    let storage_file_path = storage_file_path(&app, portable)?;
    Ok(StorageStartupState {
        store_path: if portable {
            storage_file_path.clone()
        } else {
            PathBuf::from(STORAGE_FILE_NAME)
        },
        storage_file_path,
        portable,
    })
}

/// Tracks backend processes started by updater workflows so the Tauri process
/// owns their lifetime.
#[derive(Default)]
pub struct BackendProcessManager {
    shutting_down: AtomicBool,
    instances: Mutex<Vec<BackendInstance>>,
}

#[derive(Clone, PartialEq, Eq)]
struct BackendInstance {
    pid_file: PathBuf,
    service_path: PathBuf,
}

impl BackendInstance {
    fn from_config(config: &UpdaterConfig) -> Result<Self, String> {
        Ok(Self {
            pid_file: std::path::absolute(backend_pid_path(config))
                .map_err(|error| error.to_string())?,
            service_path: backend_service_path(config).map_err(|error| error.to_string())?,
        })
    }

    fn stop(&self) -> Result<(), String> {
        system_log(
            "DEBUG",
            "backend_process",
            format!("Stopping backend for pid_file={}", self.pid_file.display()),
        );
        stop_backend_pid_file(&self.pid_file, Some(&self.service_path))
    }
}

impl BackendProcessManager {
    /// Stopping Python closes the transport. Reject recovery requests from the
    /// still-live WebView before the first shutdown signal reaches the child.
    pub fn begin_shutdown(&self) {
        self.shutting_down.store(true, Ordering::Release);
    }

    fn ensure_running(&self) -> Result<(), String> {
        if self.shutting_down.load(Ordering::Acquire) {
            return Err("Application is shutting down".into());
        }
        Ok(())
    }

    /// Remembers the ownership information needed during application shutdown.
    pub fn remember_config(&self, config: &UpdaterConfig) -> Result<(), String> {
        self.remember_instance(&BackendInstance::from_config(config)?)
    }

    /// Stops the backend without terminating a PID reused by another install.
    pub fn stop_for_config(&self, config: &UpdaterConfig) -> Result<(), String> {
        let instance = BackendInstance::from_config(config)?;
        self.remember_instance(&instance)?;
        instance.stop()
    }

    /// Attempts cleanup for every instance, using the same ownership check.
    pub fn stop_all(&self) -> Result<(), String> {
        let instances = self
            .instances
            .lock()
            .map_err(|_| "backend pid-file lock poisoned")?
            .clone();
        let mut failure = None;
        for instance in instances {
            if let Err(error) = instance.stop() {
                failure.get_or_insert(error);
            }
        }
        failure.map_or(Ok(()), Err)
    }

    fn remember_instance(&self, instance: &BackendInstance) -> Result<(), String> {
        self.ensure_running()?;
        let mut instances = self
            .instances
            .lock()
            .map_err(|_| "backend pid-file lock poisoned")?;
        if !instances.contains(instance) {
            instances.push(instance.clone());
        }
        Ok(())
    }
}

impl Drop for BackendProcessManager {
    /// Handles the drop workflow.
    fn drop(&mut self) {
        let _ = self.stop_all();
    }
}

/// Performs the updater get startup state operation.
#[tauri::command]
pub fn updater_get_startup_state(app: AppHandle) -> Result<UpdaterStartupState, String> {
    system_log("DEBUG", "updater", "Updater startup state requested");
    let portable = is_portable_install(&app);
    let default_install_path = default_install_path();
    let stored_install_path = if portable {
        None
    } else {
        read_stored_install_path(&app, false)?.filter(|path| path_exists_non_empty(path))
    };
    let install_path = if portable {
        PathBuf::from(".")
    } else {
        stored_install_path
            .clone()
            .unwrap_or_else(|| default_install_path.clone())
    };
    let manager = config_manager_for_install_path(&app, &install_path, portable)?;
    let config = public_updater_config(&manager.config, &mirrorc_dir(&app)?)?;
    let baas_root_exists_non_empty = portable || stored_install_path.is_some();
    let has_previous_setup = if portable {
        // Portable storage sets base_dir to "." even on its first launch.
        read_client_storage(&app, true)?.is_some_and(|value| {
            value
                .get("baasAutoPassword")
                .and_then(serde_json::Value::as_str)
                .is_some_and(|password| !password.is_empty())
        })
    } else {
        stored_install_path.is_some()
    };
    let (legacy_migration_available, legacy_migration_pending) = if has_previous_setup {
        (false, None)
    } else {
        let discover = || -> Result<_, String> {
            let directory = legacy_migration_directory()?;
            let portable_root = portable.then(|| current_exe_dir(&app)).flatten();
            let pending = legacy_ui::pending(&directory, portable_root.as_deref())
                .map_err(|error| error.message())?;
            let available = pending.is_none()
                && legacy_ui::available(&directory, portable_root.as_deref())
                    .map_err(|error| error.message())?;
            Ok((available, pending))
        };
        discover().unwrap_or_else(|error| {
            system_log("WARNING", "updater", format!("Skipping legacy migration: {error}"));
            (false, None)
        })
    };

    Ok(UpdaterStartupState {
        config_path: manager.config_path,
        config,
        default_install_path,
        install_path,
        portable,
        baas_root_exists_non_empty,
        legacy_migration_available,
        legacy_migration_pending,
    })
}

/// Consume the desktop handoff after the user chooses whether to migrate.
#[tauri::command]
pub fn updater_decide_legacy_migration(
    app: AppHandle,
    accept: bool,
) -> Result<Option<LegacyAppearance>, String> {
    let portable_root = is_portable_install(&app)
        .then(|| current_exe_dir(&app))
        .flatten();
    let directory = legacy_migration_directory()?;
    legacy_ui::decide(&directory, accept, portable_root.as_deref()).map_err(|error| {
        let message = error.message();
        system_log("WARNING", "updater", format!("Could not use legacy migration: {message}"));
        message
    })
}

fn legacy_migration_directory() -> Result<PathBuf, String> {
    directories::BaseDirs::new()
        .map(|dirs| legacy_ui::migration_directory(dirs.data_local_dir()))
        .ok_or_else(|| "Cannot locate the user application data directory".into())
}

/// Performs the updater update config operation.
#[tauri::command]
pub fn updater_update_config(
    app: AppHandle,
    request: UpdaterConfigUpdateRequest,
) -> Result<serde_json::Value, String> {
    system_log(
        "INFO",
        "updater",
        format!(
            "Updater config change requested channel={:?} no_update={:?} git_backend={:?} transport={:?} cdk_present={}",
            request.channel,
            request.no_update,
            request.git_backend,
            request.transport,
            request
                .mirrorc_cdk
                .as_deref()
                .map(str::trim)
                .is_some_and(|value| !value.is_empty())
        ),
    );
    let portable = is_portable_install(&app);
    let request_baas_root_path = if portable {
        Some(PathBuf::from("."))
    } else {
        request.baas_root_path.clone()
    };
    let mut manager = ensure_config_for_install_path(&app, request_baas_root_path.as_deref())?;
    let parsed_channel = match request.channel.as_deref() {
        Some(value) => Some(UpdateChannel::parse(value).map_err(|error| error.message())?),
        None => None,
    };
    let parsed_git_backend = match request.git_backend.as_deref() {
        Some(value) => Some(GitBackend::parse(value).map_err(|error| error.message())?),
        None => None,
    };
    let parsed_transport = request
        .transport
        .as_deref()
        .map(BackendTransport::parse)
        .transpose()
        .map_err(|error| error.message())?;
    let channel = parsed_channel.unwrap_or(manager.config.general.channel);
    let source = request
        .backend_update_source
        .as_deref()
        .map(|name| BackendSource::parse(channel, name))
        .transpose()
        .map_err(|error| error.message())?;
    manager
        .update(|config| {
            if let Some(path) = request_baas_root_path {
                config.paths.baas_root_path = persisted_baas_root_path(&path, portable);
            }
            if let Some(channel) = parsed_channel {
                config.general.channel = channel;
            }
            if let Some(runtime) = request.runtime_path {
                config.python.runtime_path = runtime;
            }
            if let Some(no_update) = request.no_update {
                config.general.no_update = no_update;
            }
            if let Some(git_backend) = parsed_git_backend {
                config.general.git_backend = git_backend;
            }
            if let Some(transport) = parsed_transport {
                config.general.transport = transport;
            }
            if let Some(source) = source {
                config.desktop.backend_update_source = Some(source.name().into());
            }
        })
        .map_err(|error| error.message())?;
    let directory = mirrorc_dir(&app)?;
    if let Some(cdk) = request.mirrorc_cdk {
        mirrorc_credentials::store(&directory, &cdk)?;
    }
    public_updater_config(&manager.config, &directory)
}

#[tauri::command]
pub async fn updater_validate_mirrorc_cdk(
    app: AppHandle,
    request: MirrorCValidateRequest,
) -> Result<MirrorCValidateReport, String> {
    let manager = ensure_default_config(&app)?;
    let channel = parse_requested_channel(request.channel.as_deref(), manager.config.general.channel)?;
    let cdk = match request.cdk {
        Some(cdk) => cdk,
        None => mirrorc_credentials::load(&mirrorc_dir(&app)?)?,
    };
    tauri::async_runtime::spawn_blocking(move || validate(&cdk, channel))
        .await.map_err(|_| "MirrorChyan validation worker failed".to_string())
}

/// Handles the tauri client check update workflow.
#[tauri::command]
pub async fn tauri_client_check_update(
    app: AppHandle,
    request: TauriClientUpdateRequest,
) -> Result<serde_json::Value, String> {
    system_log(
        "DEBUG",
        "client_update",
        "Tauri client update check requested",
    );
    let current_version = request
        .current_version
        .filter(|value| !value.trim().is_empty())
        .map(|value| display_version(&value))
        .unwrap_or_else(|| display_version(&app.package_info().version.to_string()));
    let endpoints = client_update_endpoints(&app)
        .iter()
        .map(|endpoint| endpoint.to_string())
        .collect::<Vec<_>>();
    let probe_urls = endpoints
        .iter()
        .map(|endpoint| (endpoint.clone(), endpoint.clone()))
        .collect::<Vec<_>>();
    let ranking_path = client_update_ranking_path(&app)?;
    let mut selector =
        SourceSelector::load(Some(&ranking_path), &endpoints).map_err(|error| error.message())?;

    loop {
        let endpoint = selector
            .next_source(
                &probe_urls,
                &HttpSourceProbe,
                &baas_updater::NoopOutput,
                "client update",
            )
            .map_err(|error| error.message())?;
        let parsed = endpoint
            .parse::<url::Url>()
            .map_err(|error| error.to_string())?;
        let updater = client_updater_builder(&app)?
            .endpoints(vec![parsed])
            .map_err(|error| error.to_string())?
            .build()
            .map_err(|error| error.to_string())?;
        match updater.check().await {
            Ok(update) => {
                selector
                    .mark_succeeded(&endpoint)
                    .map_err(|error| error.message())?;
                let available = update.as_ref().map(|update| display_version(&update.version));
                system_log(
                    "INFO",
                    "client_update",
                    format!("Desktop client check current={current_version} available={available:?}"),
                );
                return Ok(match update {
                    Some(update) => serde_json::json!({
                        "updateAvailable": true,
                        "checking": false,
                        "currentVersion": current_version,
                        "version": display_version(&update.version),
                        "body": update.body.unwrap_or_default(),
                        "date": update.date.map(|date| date.to_string()).unwrap_or_default(),
                        "endpoint": endpoint,
                        "lastChecked": current_time_millis(),
                        "error": null,
                    }),
                    None => serde_json::json!({
                        "updateAvailable": false,
                        "checking": false,
                        "currentVersion": current_version,
                        "version": null,
                        "body": "",
                        "date": "",
                        "endpoint": endpoint,
                        "lastChecked": current_time_millis(),
                        "error": null,
                    }),
                });
            }
            Err(error) => {
                system_log(
                    "WARNING",
                    "client_update",
                    format!("Client update endpoint {endpoint} failed: {error}"),
                );
                selector
                    .mark_failed(&endpoint)
                    .map_err(|error| error.message())?;
            }
        }
    }
}

/// Downloads and installs a desktop client update with source failover.
#[tauri::command]
pub async fn tauri_client_download_and_install(
    app: AppHandle,
    on_event: Channel<ClientUpdateEvent>,
) -> Result<serde_json::Value, String> {
    let endpoints = client_update_endpoints(&app)
        .iter()
        .map(|endpoint| endpoint.to_string())
        .collect::<Vec<_>>();
    let probe_urls = endpoints
        .iter()
        .map(|endpoint| (endpoint.clone(), endpoint.clone()))
        .collect::<Vec<_>>();
    let ranking_path = client_update_ranking_path(&app)?;
    let mut selector =
        SourceSelector::load(Some(&ranking_path), &endpoints).map_err(|error| error.message())?;

    loop {
        let endpoint = selector
            .next_source(
                &probe_urls,
                &HttpSourceProbe,
                &baas_updater::NoopOutput,
                "client update",
            )
            .map_err(|error| error.message())?;
        let parsed = endpoint
            .parse::<url::Url>()
            .map_err(|error| error.to_string())?;
        let updater = client_updater_builder(&app)?
            .endpoints(vec![parsed])
            .map_err(|error| error.to_string())?
            .build()
            .map_err(|error| error.to_string())?;
        let attempt = match updater.check().await {
            Ok(Some(update)) => {
                system_log(
                    "INFO",
                    "client_update",
                    format!("Downloading desktop client {}", display_version(&update.version)),
                );
                let mut first_chunk = true;
                #[cfg(windows)]
                if crate::portable_client_update::is_portable_client(&app) {
                    crate::portable_client_update::validate_download(&app, &update.download_url)?;
                    let download = update
                        .download(
                            |chunk_length, content_length| {
                                if first_chunk {
                                    first_chunk = false;
                                    let _ = on_event
                                        .send(ClientUpdateEvent::Started { content_length });
                                }
                                let _ = on_event.send(ClientUpdateEvent::Progress { chunk_length });
                            },
                            || {
                                let _ = on_event.send(ClientUpdateEvent::Finished);
                            },
                        )
                        .await;
                    let bytes = match download {
                        Ok(bytes) => bytes,
                        Err(error) => {
                            system_log(
                                "WARNING",
                                "client_update",
                                format!("Portable download from {endpoint} failed: {error}"),
                            );
                            selector
                                .mark_failed(&endpoint)
                                .map_err(|error| error.message())?;
                            continue;
                        }
                    };
                    let helper_app = app.clone();
                    let version = update.version.clone();
                    selector
                        .mark_succeeded(&endpoint)
                        .map_err(|error| error.message())?;
                    tauri::async_runtime::spawn_blocking(move || {
                        crate::portable_client_update::prepare(&helper_app, bytes, version)
                    })
                    .await
                    .map_err(|error| error.to_string())??;
                    let exiting = app.clone();
                    system_log("INFO", "client_update", "Portable update ready for restart");
                    tauri::async_runtime::spawn(async move {
                        tokio::time::sleep(Duration::from_millis(300)).await;
                        exiting.exit(0);
                    });
                    return Ok(serde_json::json!({ "restartManaged": true }));
                }
                update
                    .download_and_install(
                        |chunk_length, content_length| {
                            if first_chunk {
                                first_chunk = false;
                                let _ =
                                    on_event.send(ClientUpdateEvent::Started { content_length });
                            }
                            let _ = on_event.send(ClientUpdateEvent::Progress { chunk_length });
                        },
                        || {
                            let _ = on_event.send(ClientUpdateEvent::Finished);
                        },
                    )
                    .await
                    .map(|_| true)
                    .map_err(|error| error.to_string())
            }
            Ok(None) => Ok(false),
            Err(error) => Err(error.to_string()),
        };
        match attempt {
            Ok(installed) => {
                selector
                    .mark_succeeded(&endpoint)
                    .map_err(|error| error.message())?;
                system_log(
                    "INFO",
                    "client_update",
                    format!("Desktop client update installed={installed}"),
                );
                return Ok(serde_json::Value::Bool(installed));
            }
            Err(error) => {
                system_log(
                    "WARNING",
                    "client_update",
                    format!("Client update download from {endpoint} failed: {error}"),
                );
                selector
                    .mark_failed(&endpoint)
                    .map_err(|error| error.message())?;
            }
        }
    }
}

fn client_update_endpoints(app: &AppHandle) -> &'static [&'static str] {
    let _ = app;
    TAURI_UPDATE_ENDPOINTS
}

fn client_updater_builder(app: &AppHandle) -> Result<tauri_plugin_updater::UpdaterBuilder, String> {
    let builder = app.updater_builder();
    #[cfg(windows)]
    if crate::portable_client_update::is_portable_client(app) {
        return Ok(builder.target(crate::portable_client_update::portable_target()?));
    }
    #[cfg(target_os = "linux")]
    {
        use crate::linux_package::{self, Package};
        use tauri::utils::config::BundleType;
        let package = match tauri::utils::platform::bundle_type() {
            Some(BundleType::AppImage) => Package::AppImage,
            Some(BundleType::Deb) => Package::Deb,
            Some(BundleType::Rpm) => Package::Rpm,
            _ => return Err("Client updates require an AppImage, DEB or RPM installation".into()),
        };
        let builder = if matches!(package, Package::AppImage) {
            let env = app.env();
            let original = env.appimage.as_deref().map(Path::new)
                .ok_or("The original APPIMAGE path is missing; launch the AppImage file to update")?;
            builder.executable_path(linux_package::original_appimage(
                original, env.appdir.as_deref().map(Path::new),
            )?)
        } else { builder };
        return Ok(builder.target(linux_package::update_target(std::env::consts::ARCH, package)?));
    }
    #[cfg(not(target_os = "linux"))]
    Ok(builder)
}

/// Confirms the new React root committed without waiting for backend installation.
#[tauri::command]
pub fn tauri_client_update_ready(app: AppHandle) -> Result<serde_json::Value, String> {
    #[cfg(windows)]
    {
        return crate::portable_client_update::ready(&app);
    }
    #[cfg(not(windows))]
    {
        let _ = app;
        Ok(serde_json::json!({ "acknowledged": false }))
    }
}

fn client_update_ranking_path(app: &AppHandle) -> Result<PathBuf, String> {
    app.path()
        .app_data_dir()
        .map(|dir| dir.join("source-ranking").join("tauri-client.json"))
        .map_err(|error| error.to_string())
}

fn current_time_millis() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
}

/// Reads backend commit metadata without extending the installed Git repository.
#[tauri::command]
pub async fn updater_get_commit_history(
    app: AppHandle,
    request: baas_updater::history::HistoryRequest,
) -> Result<baas_updater::history::HistoryReport, String> {
    let manager = ensure_default_config(&app)?;
    let channel = request.channel.unwrap_or(manager.config.general.channel);
    let root = manager.config.baas_root();
    let current = (channel == manager.config.general.channel)
        .then(|| manager.config.general.current_baas_sha.clone());
    let cache = app
        .path()
        .app_cache_dir()
        .map_err(|error| error.to_string())?
        .join("update-history");
    tauri::async_runtime::spawn_blocking(move || {
        baas_updater::history::get_commit_history(
            &root,
            &cache,
            channel,
            current,
            &request,
            baas_updater::history::fetch_github,
        )
    })
    .await
    .map_err(|error| error.to_string())
}

/// Performs the updater check version operation.
#[tauri::command]
pub async fn updater_check_version(
    app: AppHandle,
    request: UpdaterVersionCheckRequest,
) -> Result<UpdaterVersionCheckReport, String> {
    system_log(
        "DEBUG",
        "updater",
        format!(
            "Backend version check requested channel={:?}",
            request.channel
        ),
    );
    let manager = ensure_default_config(&app)?;
    let channel =
        parse_requested_channel(request.channel.as_deref(), manager.config.general.channel)?;
    let has_cdk = !mirrorc_credentials::load(&mirrorc_dir(&app)?)?.is_empty();
    tauri::async_runtime::spawn_blocking(move || {
        let config = &manager.config;
        let source = BackendSource::configured(config, channel, has_cdk);
        let local = installed_version(&config.baas_root(), &config.general.current_baas_sha);
        let (source, remote) = if source == BackendSource::MirrorChyan {
            if !has_cdk {
                return Err("The selected MirrorChyan source requires a CDK".to_string());
            }
            (source, crate::mirrorc_validation::remote_version(channel)?)
        } else {
            let branch = repository_branch(RepositoryKind::Main).map_err(|error| error.message())?;
            let use_cli = match config.general.git_backend {
                GitBackend::Git2 => false,
                GitBackend::Auto => RealGitExecutor.has_cli(),
                GitBackend::GitCli => true,
            };
            let ranking = config.source_ranking_dir().join("main.json");
            source
                .check_git(channel, &ranking, move |url| {
                    let timeout = Duration::from_secs(15);
                    if use_cli {
                        git_ls_remote_with_timeout(url, &branch, timeout).map_err(UpdaterError::Git)
                    } else {
                        git_http_branch_sha(url, &branch, timeout)
                    }
                })
                .map_err(|error| error.message())?
        };
        let report = UpdaterVersionCheckReport {
            update_available: source.update_available(
                &config.baas_root(),
                local.as_deref(),
                &remote,
            ),
            local,
            remote: Some(remote),
            channel: channel.as_str().to_string(),
            method: source.name().to_owned(),
        };
        system_log(
            "INFO",
            "updater",
            format!(
                "Desktop backend check local={:?} remote={:?} updateAvailable={}",
                report.local, report.remote, report.update_available
            ),
        );
        Ok(report)
    })
    .await
    .map_err(|error| error.to_string())?
}

/// Verifies the updater test sha methods behavior.
#[tauri::command]
pub async fn updater_test_sha_methods(
    app: AppHandle,
    request: UpdaterShaTestRequest,
) -> Result<Vec<UpdaterShaTestReport>, String> {
    system_log(
        "INFO",
        "updater",
        format!(
            "All SHA connectivity tests requested channel={:?}",
            request.channel
        ),
    );
    let manager = ensure_default_config(&app)?;
    let channel =
        parse_requested_channel(request.channel.as_deref(), manager.config.general.channel)?;
    let timeout = sha_test_timeout(request.timeout);
    let branch = repository_branch(RepositoryKind::Main).map_err(|error| error.message())?;
    let mut tasks = JoinSet::new();
    for (order, (name, url)) in sha_method_sources(channel).into_iter().enumerate() {
        let branch = branch.clone();
        tasks.spawn(run_sha_probe(channel, name, order as i32, url, branch, timeout));
    }

    let mut reports = Vec::new();
    while let Some(result) = tasks.join_next().await {
        reports.push(result.map_err(|error| error.to_string())?);
    }
    Ok(reports)
}

/// Verifies the updater test sha method behavior.
#[tauri::command]
pub async fn updater_test_sha_method(
    app: AppHandle,
    request: UpdaterSingleShaTestRequest,
) -> Result<UpdaterShaTestReport, String> {
    system_log(
        "DEBUG",
        "updater",
        format!("SHA connectivity test requested method={}", request.method),
    );
    let manager = ensure_default_config(&app)?;
    let channel =
        parse_requested_channel(request.channel.as_deref(), manager.config.general.channel)?;
    let timeout = sha_test_timeout(request.timeout);
    let branch = repository_branch(RepositoryKind::Main).map_err(|error| error.message())?;
    let name = request.method.trim().to_string();
    let (order, url) = sha_method_sources(channel)
        .into_iter()
        .enumerate()
        .find(|(_, (method, _))| method == &name)
        .map(|(index, (_, url))| (index as i32, url))
        .unwrap_or((-1, None));
    Ok(run_sha_probe(channel, name, order, url, branch, timeout).await)
}

/// Performs the updater start workflow operation.
#[tauri::command]
pub fn updater_start_workflow(
    app: AppHandle,
    request: UpdaterWorkflowRequest,
    manager: State<'_, UpdaterTermManager>,
    backend: State<'_, BackendProcessManager>,
    pipe: State<'_, BackendPipeManager>,
    shm: State<'_, BackendShmManager>,
) -> Result<SessionMetadata, String> {
    backend.ensure_running()?;
    system_log(
        "INFO",
        "updater",
        format!(
            "Updater workflow requested install_path={:?} launch={:?}",
            request.install_path, request.launch
        ),
    );
    let portable = is_portable_install(&app);
    let legacy_migration = if request.legacy_migration.unwrap_or(false) {
        let directory = legacy_migration_directory()?;
        let portable_root = if portable {
            Some(current_exe_dir(&app).ok_or("Cannot locate the portable BAAS directory")?)
        } else {
            None
        };
        let pending = legacy_ui::pending(&directory, portable_root.as_deref())
            .map_err(|error| error.message())?
            .ok_or("The legacy BAAS snapshot could not be found")?;
        Some((legacy_ui::pending_path(&directory), pending.install_path))
    } else {
        None
    };
    let (install_path, mut config_manager) = if let Some((_, path)) = &legacy_migration {
        let config_path = if portable {
            portable_config_path(&app)?
        } else {
            path.join("setup.toml")
        };
        validate_persistent_client_path(&app, &config_path)?;
        let mut manager = load_config_recovering_invalid(config_path)?;
        manager.config.paths.baas_root_path = persisted_baas_root_path(path, portable);
        let install_path = if portable {
            PathBuf::from(".")
        } else {
            path.clone()
        };
        (install_path, manager)
    } else {
        let initial_config_manager = ensure_default_config(&app)?;
        let install_path = if portable {
            PathBuf::from(".")
        } else {
            request.install_path
                .or_else(|| non_empty_path(&initial_config_manager.config.paths.baas_root_path))
                .unwrap_or_else(default_install_path)
        };
        let manager = ensure_config_for_install_path(&app, Some(&install_path))?;
        (install_path, manager)
    };
    backend.stop_for_config(&config_manager.config)?;
    let mut next_config = config_manager.config.clone();
    next_config.paths.baas_root_path = persisted_baas_root_path(&install_path, portable);
    backend.stop_for_config(&next_config)?;
    backend.remember_config(&next_config)?;

    // The updater launch stage checks both WorkflowOptions.launch and
    // general.launch. Persisting this makes setup.toml reflect the app mode.
    config_manager
        .update(|config| {
            config.paths.baas_root_path = persisted_baas_root_path(&install_path, portable);
            config.general.launch = request.launch.unwrap_or(true);
        })
        .map_err(|error| error.message())?;

    // Allocate the native endpoint for the first launch. Authentication must
    // attach to this process, not start a second backend after BackendReady.
    pipe.close_all()?;
    shm.close_all()?;
    let pipe_name = if config_manager.config.general.launch
        && config_manager.config.general.transport == BackendTransport::Pipe
    {
        let name = backend_pipe_endpoint();
        pipe.configure(name.clone())?;
        Some(name)
    } else {
        None
    };
    let shm_name = if config_manager.config.general.launch
        && config_manager.config.general.transport == BackendTransport::Shm
    {
        let name = backend_shm_endpoint();
        shm.configure(name.clone())?;
        Some(name)
    } else {
        None
    };
    let credential_dir = mirrorc_dir(&app)?;
    let session = manager.start(
        app,
        WorkflowOptions {
            config_path: Some(config_manager.config_path),
            mirrorc_credential_dir: Some(credential_dir),
            legacy_migration_dir: legacy_migration.map(|(snapshot, _)| snapshot),
            install_path: Some(install_path),
            backend_update: request.backend_update,
            launch: request.launch.unwrap_or(true),
            pipe_name,
            shm_name,
        },
    );
    if session.is_err() {
        let _ = shm.close_all();
    }
    session
}

/// Performs the updater reset backend auth and restart operation.
#[tauri::command]
pub fn updater_reset_backend_auth_and_restart(
    app: AppHandle,
    setup: State<'_, UpdaterTermManager>,
    backend: State<'_, BackendProcessManager>,
    pipe: State<'_, BackendPipeManager>,
    shm: State<'_, BackendShmManager>,
) -> Result<BackendReadyPayload, String> {
    backend.ensure_running()?;
    system_log(
        "WARNING",
        "backend_auth",
        "Backend authentication reset requested",
    );
    let manager = ensure_default_config(&app)?;
    backend.stop_for_config(&manager.config)?;
    pipe.close_all()?;
    shm.close_all()?;
    delete_backend_auth_files(&manager.config)?;

    let port = available_backend_port()?;
    let capture = setup.capture_sender();
    backend.remember_config(&manager.config)?;
    let mut spawned = match manager.config.general.transport {
        BackendTransport::Shm => {
            start_backend_shm_detached(&manager.config, port, &shm, capture.as_ref())?
        }
        BackendTransport::Pipe => {
            let name = backend_pipe_endpoint();
            let child = start_backend_pipe_detached(&manager.config, port, &name, capture.as_ref())?;
            pipe.configure(name)?;
            child
        }
        BackendTransport::Websocket => {
            start_backend_detached(&manager.config, port, capture.as_ref())?
        }
    };
    wait_for_backend_transport_ready(
        &mut spawned,
        port,
        manager.config.general.transport,
        &pipe,
        &shm,
    )?;
    spawned.detach();
    system_log(
        "INFO",
        "backend_process",
        format!("Backend restarted and ready port={port}"),
    );

    Ok(BackendReadyPayload {
        base_backend_addr: "127.0.0.1".to_string(),
        base_backend_port: port,
    })
}

/// Restarts the managed backend for the selected frontend transport.
#[tauri::command]
pub fn backend_transport_start(
    app: AppHandle,
    setup: State<'_, UpdaterTermManager>,
    backend: State<'_, BackendProcessManager>,
    pipe: State<'_, BackendPipeManager>,
    shm: State<'_, BackendShmManager>,
    mode: String,
) -> Result<BackendReadyPayload, String> {
    backend.ensure_running()?;
    let transport = BackendTransport::parse(&mode).map_err(|error| error.message())?;
    let mut manager = ensure_default_config(&app)?;
    manager
        .update(|config| config.general.transport = transport)
        .map_err(|error| error.message())?;
    backend.stop_for_config(&manager.config)?;
    pipe.close_all()?;
    shm.close_all()?;

    let port = available_backend_port()?;
    let capture = setup.capture_sender();
    backend.remember_config(&manager.config)?;
    let mut spawned = match transport {
        BackendTransport::Websocket => {
            start_backend_detached(&manager.config, port, capture.as_ref())?
        }
        BackendTransport::Pipe => {
            let pipe_name = backend_pipe_endpoint();
            let child =
                start_backend_pipe_detached(&manager.config, port, &pipe_name, capture.as_ref())?;
            pipe.configure(pipe_name)?;
            child
        }
        BackendTransport::Shm => {
            start_backend_shm_detached(&manager.config, port, &shm, capture.as_ref())?
        }
    };
    wait_for_backend_transport_ready(&mut spawned, port, transport, &pipe, &shm)?;
    spawned.detach();
    system_log(
        "INFO",
        "backend_process",
        format!("Backend transport ready mode={mode} port={port}"),
    );
    Ok(BackendReadyPayload {
        base_backend_addr: "127.0.0.1".to_string(),
        base_backend_port: port,
    })
}

/// Performs the updater abort workflow operation.
#[tauri::command]
pub fn updater_abort_workflow(
    request: Option<WorkflowAbortRequest>,
    manager: State<'_, UpdaterTermManager>,
) -> Result<WorkflowAbortReport, String> {
    system_log("WARNING", "updater", "Updater workflow abort requested");
    manager.abort(request.unwrap_or_default())
}

/// Performs the updater terminal snapshot operation.
#[tauri::command]
pub fn updater_terminal_snapshot(
    after_transcript_revision: Option<u64>,
    manager: State<'_, UpdaterTermManager>,
) -> Result<TerminalSnapshot, String> {
    manager.snapshot(after_transcript_revision)
}

/// Releases the capture once Setup has finished with this session.
#[tauri::command]
pub fn updater_finish_terminal_capture(
    manager: State<'_, UpdaterTermManager>,
    session_id: String,
) -> Result<(), String> {
    manager.finish_capture(&session_id)
}

/// Performs the updater resize term operation.
#[tauri::command]
pub fn updater_resize_term(
    manager: State<'_, UpdaterTermManager>,
    rows: u16,
    cols: u16,
) -> Result<(), String> {
    system_log(
        "DEBUG",
        "updater_terminal",
        "Updater terminal resize requested",
    );
    manager.resize(rows, cols)
}

/// Returns the parse requested channel result.
fn parse_requested_channel(
    requested: Option<&str>,
    fallback: UpdateChannel,
) -> Result<UpdateChannel, String> {
    match requested {
        Some(value) if !value.trim().is_empty() => {
            UpdateChannel::parse(value).map_err(|error| error.message())
        }
        _ => Ok(fallback),
    }
}

/// Verifies the sha test timeout behavior.
fn sha_test_timeout(timeout: Option<f64>) -> Duration {
    Duration::from_secs_f64(
        timeout
            .unwrap_or(SHA_TEST_TIMEOUT_SECONDS)
            .clamp(0.1, SHA_TEST_TIMEOUT_SECONDS),
    )
}

/// Performs the run sha probe operation.
async fn run_sha_probe(
    channel: UpdateChannel,
    name: String,
    order: i32,
    url: Option<String>,
    branch: String,
    timeout: Duration,
) -> UpdaterShaTestReport {
    let start = Instant::now();
    let worker_name = name.clone();
    let worker = tauri::async_runtime::spawn_blocking(move || {
        let result = match url {
            Some(url) if RealGitExecutor.has_cli() => {
                git_ls_remote_with_timeout(&url, &branch, timeout)
            }
            Some(url) => git_http_branch_sha(&url, &branch, timeout).map_err(|error| error.message()),
            None if worker_name == "mirrorc" => {
                crate::mirrorc_validation::remote_version_with_timeout(channel, timeout)
            }
            None => Err("Unknown revision source".to_owned()),
        };
        UpdaterShaTestReport {
            success: result.is_ok(),
            name: worker_name,
            order: if result.is_ok() { order } else { -1 },
            duration: start.elapsed().as_secs_f64(),
            value: result.as_ref().ok().cloned(),
            error: result.err(),
        }
    });

    match time::timeout(timeout + Duration::from_millis(100), worker).await {
        Ok(Ok(report)) => report,
        Ok(Err(error)) => UpdaterShaTestReport {
            success: false,
            name,
            order: -1,
            duration: start.elapsed().as_secs_f64(),
            value: None,
            error: Some(error.to_string()),
        },
        Err(_) => UpdaterShaTestReport {
            success: false,
            name,
            order: -1,
            duration: timeout.as_secs_f64(),
            value: None,
            error: Some(format!(
                "git ls-remote timed out after {:.1}s",
                timeout.as_secs_f64()
            )),
        },
    }
}

/// Handles the sha method sources workflow.
fn sha_method_sources(channel: UpdateChannel) -> Vec<(String, Option<String>)> {
    let mut sources = git_sources(channel)
        .map(|source| (source.name().to_owned(), source.git_url().map(str::to_owned)))
        .collect::<Vec<_>>();
    if channel == UpdateChannel::Stable {
        sources.insert(1, ("mirrorc".into(), None));
    }
    sources
}

/// Handles the git ls remote with timeout workflow.
fn git_ls_remote_with_timeout(
    url: &str,
    branch: &str,
    timeout: Duration,
) -> Result<String, String> {
    let git = git_cli_executable().ok_or_else(|| "git CLI executable not found".to_string())?;
    let mut command = Command::new(git);
    hide_command_window(&mut command);
    baas_updater::repo::configure_git_cli_command(&mut command);
    command
        .arg("-c")
        .arg("credential.interactive=never")
        .arg("ls-remote")
        .arg("--heads")
        .arg(url)
        .arg(branch)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command.spawn().map_err(|error| error.to_string())?;
    let start = Instant::now();
    loop {
        if child
            .try_wait()
            .map_err(|error| error.to_string())?
            .is_some()
        {
            let output = child
                .wait_with_output()
                .map_err(|error| error.to_string())?;
            if !output.status.success() {
                return Err(baas_updater::repo::git_probe_reason(&output.stderr).into());
            }
            return String::from_utf8_lossy(&output.stdout)
                .split_whitespace()
                .next()
                .filter(|sha| !sha.is_empty())
                .map(ToOwned::to_owned)
                .ok_or_else(|| "remote branch not found".to_string());
        }
        if start.elapsed() >= timeout {
            let _ = child.kill();
            let _ = child.wait();
            return Err(format!(
                "git ls-remote timed out after {:.1}s",
                timeout.as_secs_f64()
            ));
        }
        thread::sleep(Duration::from_millis(25));
    }
}

/// Handles the hide command window workflow.
#[cfg(target_os = "windows")]
fn hide_command_window(command: &mut Command) {
    use std::os::windows::process::CommandExt;
    command.creation_flags(0x08000000);
}

/// Handles the hide command window workflow.
#[cfg(not(target_os = "windows"))]
fn hide_command_window(_command: &mut Command) {}

fn normalized_adb_serial(serial: Option<&str>) -> Result<String, String> {
    let serial = serial.unwrap_or("").trim();
    if serial.is_empty() || serial == "auto" {
        return Ok("emulator-5556".to_string());
    }
    Ok(serial.to_string())
}

#[cfg(not(target_os = "macos"))]
fn adb_executable() -> PathBuf {
    PathBuf::from("adb")
}

#[cfg(target_os = "macos")]
fn adb_executable() -> PathBuf {
    let home = std::env::var_os("HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from);
    let android_home = std::env::var_os("ANDROID_HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from);
    let android_sdk_root = std::env::var_os("ANDROID_SDK_ROOT")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from);
    let fallbacks = macos_adb_fallback_candidates(
        home.as_deref(),
        android_home.as_deref(),
        android_sdk_root.as_deref(),
    );
    discover_macos_adb(std::env::var_os("PATH").as_deref(), &fallbacks)
        .unwrap_or_else(|| PathBuf::from("adb"))
}

#[cfg(any(target_os = "macos", test))]
fn macos_adb_fallback_candidates(
    home: Option<&Path>,
    android_home: Option<&Path>,
    android_sdk_root: Option<&Path>,
) -> Vec<PathBuf> {
    let mut candidates = vec![
        PathBuf::from("/opt/homebrew/bin/adb"),
        PathBuf::from("/usr/local/bin/adb"),
    ];
    for sdk_root in [android_home, android_sdk_root].into_iter().flatten() {
        candidates.push(sdk_root.join("platform-tools").join("adb"));
    }
    if let Some(home) = home {
        candidates.push(home.join("Library/Android/sdk/platform-tools/adb"));
    }
    candidates.push(PathBuf::from(
        "/Applications/MuMuPlayer.app/Contents/MacOS/MuMuEmulator.app/Contents/MacOS/tools/adb",
    ));
    if let Some(home) = home {
        candidates.push(home.join(
            "Applications/MuMuPlayer.app/Contents/MacOS/MuMuEmulator.app/Contents/MacOS/tools/adb",
        ));
    }
    candidates.push(PathBuf::from(
        "/Applications/MuMuPlayer.app/Contents/MacOS/tools/adb",
    ));
    if let Some(home) = home {
        candidates.push(home.join("Applications/MuMuPlayer.app/Contents/MacOS/tools/adb"));
    }
    candidates.push(PathBuf::from(
        "/Applications/MuMuPlayerPro.app/Contents/MacOS/MuMuEmulator.app/Contents/MacOS/tools/adb",
    ));
    candidates.push(PathBuf::from(
        "/Applications/MuMuPlayerPro.app/Contents/MacOS/tools/adb",
    ));
    candidates
}

#[cfg(any(target_os = "macos", test))]
fn is_executable_file(path: &Path) -> bool {
    let Ok(metadata) = fs::metadata(path) else {
        return false;
    };
    if !metadata.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        metadata.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        true
    }
}

#[cfg(any(target_os = "macos", test))]
fn discover_macos_adb(
    path_env: Option<&std::ffi::OsStr>,
    fallback_candidates: &[PathBuf],
) -> Option<PathBuf> {
    let path_candidates = path_env
        .into_iter()
        .flat_map(std::env::split_paths)
        .filter(|dir| !dir.as_os_str().is_empty())
        .map(|dir| dir.join("adb"));
    path_candidates
        .chain(fallback_candidates.iter().cloned())
        .find(|candidate| is_executable_file(candidate))
}

fn adb_output(serial: &str, args: &[&str], log: &mut Vec<String>) -> Result<String, String> {
    let mut command = Command::new(adb_executable());
    command.arg("-s").arg(serial).args(args);
    hide_command_window(&mut command);
    let output = command.output().map_err(|error| {
        format!("failed to run adb. Ensure adb is installed and available in PATH: {error}")
    })?;
    let stdout = String::from_utf8_lossy(&output.stdout).to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).to_string();
    log.push(format!("adb -s {serial} {}", args.join(" ")));
    if !stdout.trim().is_empty() {
        log.push(stdout.trim().to_string());
    }
    if !stderr.trim().is_empty() {
        log.push(stderr.trim().to_string());
    }
    if !output.status.success() {
        return Err(format!(
            "adb command failed: adb -s {serial} {}\n{}{}",
            args.join(" "),
            stdout,
            stderr
        ));
    }
    Ok(stdout)
}

fn adb_checked(serial: &str, args: &[&str], log: &mut Vec<String>) -> Result<(), String> {
    adb_output(serial, args, log).map(|_| ())
}

fn parse_overlay_display_id(dump: &str, width: u32, height: u32) -> Option<u32> {
    let mut current_id = None;
    let mut candidates = Vec::new();
    let expected_size = format!("cur={width}x{height}");
    for line in dump.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("Display: mDisplayId=") {
            let digits: String = rest.chars().take_while(|ch| ch.is_ascii_digit()).collect();
            current_id = digits.parse::<u32>().ok();
            continue;
        }
        if let Some(display_id) = current_id {
            if display_id != 0 && trimmed.contains(&expected_size) {
                candidates.push(display_id);
                current_id = None;
            }
        }
    }
    candidates.into_iter().max()
}

fn resolve_blue_archive_package(serial: &str, log: &mut Vec<String>) -> Result<String, String> {
    for package in [
        "com.RoamingStar.BlueArchive.bilibili",
        "com.RoamingStar.BlueArchive",
    ] {
        if adb_output(serial, &["shell", "pm", "path", package], log)
            .map(|output| output.contains("package:"))
            .unwrap_or(false)
        {
            return Ok(package.to_string());
        }
    }
    Err("Blue Archive package not found on the selected adb device".to_string())
}

/// Returns the active setup.toml manager without using app-data setup storage.
pub fn ensure_default_config(app: &AppHandle) -> Result<ConfigManager, String> {
    let portable = is_portable_install(app);
    let default_install_path = default_install_path();
    let install_path = startup_install_path(app, portable, &default_install_path)?;
    config_manager_for_install_path(app, &install_path, portable)
}

/// Performs the ensure config for install path operation.
fn ensure_config_for_install_path(
    app: &AppHandle,
    install_path: Option<&Path>,
) -> Result<ConfigManager, String> {
    let portable = is_portable_install(app);
    if portable {
        return config_manager_for_install_path(app, Path::new("."), true);
    }

    let install_path = match install_path {
        Some(path) => path.to_path_buf(),
        None => startup_install_path(app, false, &default_install_path())?,
    };
    let mut manager = config_manager_for_install_path(app, &install_path, false)?;
    manager
        .update(|config| {
            config.paths.baas_root_path = install_path.to_string_lossy().to_string();
        })
        .map_err(|error| error.message())?;
    Ok(manager)
}

/// Handles the config manager for install path workflow.
fn config_manager_for_install_path(
    app: &AppHandle,
    install_path: &Path,
    portable: bool,
) -> Result<ConfigManager, String> {
    let path = if portable { portable_config_path(app)? } else { install_path.join("setup.toml") };
    validate_persistent_client_path(app, &path)?;
    let mut manager = load_config_recovering_invalid(path)?;
    mirrorc_credentials::migrate(&mut manager, &mirrorc_dir(app)?)?;
    if portable {
        normalize_portable_config(&mut manager)?;
    } else {
        manager.config.paths.baas_root_path = install_path.to_string_lossy().to_string();
    }
    Ok(manager)
}

fn mirrorc_dir(app: &AppHandle) -> Result<PathBuf, String> {
    app.path().app_local_data_dir().map_err(|error| error.to_string())
}

fn public_updater_config(
    config: &UpdaterConfig,
    directory: &Path,
) -> Result<serde_json::Value, String> {
    let mut snapshot = serde_json::to_value(config).map_err(|error| error.to_string())?;
    if let Some(snapshot) = snapshot.as_object_mut() {
        snapshot.remove("desktop");
    }
    let general = snapshot["general"]
        .as_object_mut()
        .ok_or("Missing updater configuration")?;
    general.remove("mirrorc_cdk");
    let has_cdk = !mirrorc_credentials::load(directory)?.is_empty();
    general.insert(
        "mirrorc_cdk_configured".into(),
        serde_json::Value::Bool(has_cdk),
    );
    let source = BackendSource::configured(config, config.general.channel, has_cdk);
    general.insert(
        "backend_update_source".into(),
        serde_json::Value::String(source.name().into()),
    );
    Ok(snapshot)
}

/// Loads setup.toml and recovers from malformed TOML by preserving a backup.
fn load_config_recovering_invalid(config_path: PathBuf) -> Result<ConfigManager, String> {
    match ConfigManager::load_from(&config_path) {
        Ok(manager) => Ok(manager),
        Err(error) if error.code() == "config" && config_path.exists() => {
            let backup_path = invalid_config_backup_path(&config_path);
            backup_invalid_config(&config_path, &backup_path)?;
            let manager = ConfigManager {
                config_path,
                config: UpdaterConfig::default(),
            };
            manager.save().map_err(|error| error.message())?;
            Ok(manager)
        }
        Err(error) => Err(error.message()),
    }
}

/// Returns the malformed setup.toml backup path.
fn invalid_config_backup_path(config_path: &Path) -> PathBuf {
    let timestamp = Utc::now().format("%Y%m%d-%H%M%S");
    let file_name = config_path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("setup.toml");
    config_path.with_file_name(format!("{file_name}.invalid-{timestamp}"))
}

/// Moves a malformed setup.toml aside while preserving its contents.
fn backup_invalid_config(config_path: &Path, backup_path: &Path) -> Result<(), String> {
    fs::rename(config_path, backup_path)
        .or_else(|_| {
            fs::copy(config_path, backup_path)?;
            fs::remove_file(config_path)
        })
        .map_err(|error| error.to_string())
        .map(|_| ())
}

/// Performs the startup install path operation.
fn startup_install_path(
    app: &AppHandle,
    portable: bool,
    default_install_path: &Path,
) -> Result<PathBuf, String> {
    if portable {
        return Ok(PathBuf::from("."));
    }

    Ok(read_stored_install_path(app, portable)?
        .filter(|path| path_exists_non_empty(path))
        .unwrap_or_else(|| default_install_path.to_path_buf()))
}

/// Handles the configure portable working dir workflow.
pub fn configure_portable_working_dir(app: &AppHandle) -> Result<(), String> {
    if !is_portable_install(app) {
        return Ok(());
    }
    let Some(dir) = current_exe_dir(app) else {
        return Ok(());
    };
    std::env::set_current_dir(&dir).map_err(|error| error.to_string())
}

/// Returns the normalize portable config result.
fn normalize_portable_config(manager: &mut ConfigManager) -> Result<(), String> {
    if manager.config.paths.baas_root_path == "." {
        return Ok(());
    }
    manager
        .update(|config| {
            config.paths.baas_root_path = ".".to_string();
        })
        .map_err(|error| error.message())
}

/// Handles the persisted baas root path workflow.
fn persisted_baas_root_path(path: &Path, portable: bool) -> String {
    if portable {
        ".".to_string()
    } else {
        path.to_string_lossy().to_string()
    }
}

/// Returns the is portable install result.
fn is_portable_install(app: &AppHandle) -> bool {
    portable_config_path(app)
        .map(|path| path.is_file())
        .unwrap_or(false)
}

/// Handles the portable config path workflow.
fn portable_config_path(app: &AppHandle) -> Result<PathBuf, String> {
    current_exe_dir(app).map(|directory| directory.join("setup.toml"))
        .ok_or_else(|| "Cannot locate a persistent directory beside this client".into())
}

/// Handles the current exe dir workflow.
fn current_exe_dir(app: &AppHandle) -> Option<PathBuf> {
    #[cfg(target_os = "linux")]
    if matches!(tauri::utils::platform::bundle_type(), Some(tauri::utils::config::BundleType::AppImage)) {
        let env = app.env();
        return env.appimage.as_deref().map(Path::new)
            .and_then(|path| crate::linux_package::original_appimage(path, env.appdir.as_deref().map(Path::new)).ok())
            .and_then(|path| path.parent().map(Path::to_path_buf));
    }
    let _ = app;
    std::env::current_exe()
        .ok()
        .and_then(|path| path.parent().map(Path::to_path_buf))
}

fn validate_persistent_client_path(app: &AppHandle, path: &Path) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    {
        let env = app.env();
        crate::linux_package::persistent_path(path, env.appdir.as_deref().map(Path::new))?;
    }
    let _ = (app, path);
    Ok(())
}

/// Handles the storage file path workflow.
fn storage_file_path(app: &AppHandle, portable: bool) -> Result<PathBuf, String> {
    if portable {
        return Ok(current_exe_dir(app)
            .unwrap_or_else(|| PathBuf::from("."))
            .join(STORAGE_FILE_NAME));
    }
    Ok(app
        .path()
        .app_data_dir()
        .map_err(|error| error.to_string())?
        .join(STORAGE_FILE_NAME))
}

/// Returns the read stored install path result.
fn read_stored_install_path(app: &AppHandle, portable: bool) -> Result<Option<PathBuf>, String> {
    let Some(value) = read_client_storage(app, portable)? else {
        return Ok(None);
    };
    Ok(value
        .get(STORAGE_INSTALL_DIR_KEY)
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .filter(|path| validate_persistent_client_path(app, path).is_ok()))
}

fn read_client_storage(app: &AppHandle, portable: bool) -> Result<Option<serde_json::Value>, String> {
    let path = storage_file_path(app, portable)?;
    if !path.exists() {
        return Ok(None);
    }
    let content = fs::read_to_string(path).map_err(|error| error.to_string())?;
    Ok(serde_json::from_str(&content).ok())
}

/// Handles the default install path workflow.
fn default_install_path() -> PathBuf {
    if cfg!(target_os = "windows") {
        std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
    } else if cfg!(target_os = "macos") {
        std::env::current_exe()
            .ok()
            .and_then(|exe| macos_app_adjacent_install_path_from_exe(&exe))
            .unwrap_or_else(|| {
                std::env::current_dir()
                    .map(|dir| dir.join("BAAS"))
                    .unwrap_or_else(|_| PathBuf::from("BAAS"))
            })
    } else {
        directories::BaseDirs::new()
            .map(|dirs| dirs.home_dir().join(".baas"))
            .unwrap_or_else(|| PathBuf::from(".baas"))
    }
}

/// Handles the macos app adjacent install path from exe workflow.
fn macos_app_adjacent_install_path_from_exe(exe: &Path) -> Option<PathBuf> {
    let mut ancestors = exe.ancestors();
    let _exe_path = ancestors.next()?;
    let macos_dir = ancestors.next()?;
    let contents_dir = ancestors.next()?;
    let app_dir = ancestors.next()?;

    if macos_dir.file_name()? != "MacOS"
        || contents_dir.file_name()? != "Contents"
        || app_dir.extension()? != "app"
    {
        return None;
    }

    app_dir.parent().map(|parent| parent.join("BAAS"))
}

/// Handles the path exists non empty workflow.
fn path_exists_non_empty(path: &Path) -> bool {
    !path.as_os_str().is_empty()
        && path.is_dir()
        && fs::read_dir(path)
            .map(|mut entries| entries.next().is_some())
            .unwrap_or(false)
}

/// Handles the non empty path workflow.
fn non_empty_path(value: &str) -> Option<PathBuf> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(PathBuf::from(trimmed))
    }
}

/// Performs the delete backend auth files operation.
fn delete_backend_auth_files(config: &UpdaterConfig) -> Result<(), String> {
    let auth_dir = config.baas_root().join("config");
    for filename in [
        "service_auth.json",
        "service_remembered_logins.json",
        "service_signing_key.bin",
        "service_ticket.key",
    ] {
        let path = auth_dir.join(filename);
        if path.exists() {
            fs::remove_file(&path).map_err(|error| {
                format!(
                    "failed to remove backend auth file {}: {error}",
                    path.display()
                )
            })?;
        }
    }
    Ok(())
}

/// Handles the available backend port workflow.
fn available_backend_port() -> Result<u16, String> {
    let listener = TcpListener::bind(("127.0.0.1", 0)).map_err(|error| error.to_string())?;
    listener
        .local_addr()
        .map(|addr| addr.port())
        .map_err(|error| error.to_string())
}

/// Performs the start backend detached operation.
fn start_backend_detached(
    config: &UpdaterConfig,
    port: u16,
    capture: Option<&Sender<RendererEvent>>,
) -> Result<SpawnedBackend, String> {
    let command = launch_backend_command(config, port);
    spawn_backend_detached(config, port, command, capture)
}

/// Returns a platform-native local Pipe endpoint.
fn backend_pipe_endpoint() -> String {
    #[cfg(windows)]
    return format!(r"\\.\pipe\baas-{}", uuid::Uuid::new_v4());
    #[cfg(unix)]
    return format!("/tmp/baas-{}.sock", uuid::Uuid::new_v4());
}

/// Returns an unguessable per-launch shared-memory endpoint base name.
fn backend_shm_endpoint() -> String {
    format!("baas-shm-{}", uuid::Uuid::new_v4())
}

/// Creates the native resources before Python opens the shared-memory endpoint.
fn start_backend_shm_detached(
    config: &UpdaterConfig,
    port: u16,
    shm: &BackendShmManager,
    capture: Option<&Sender<RendererEvent>>,
) -> Result<SpawnedBackend, String> {
    validate_backend_shm_support(config).map_err(|error| error.message())?;
    let name = backend_shm_endpoint();
    shm.configure(name.clone())?;
    let command = launch_backend_shm_command(config, port, &name);
    match spawn_backend_detached(config, port, command, capture) {
        Ok(spawned) => Ok(spawned),
        Err(error) => {
            let _ = shm.close_all();
            Err(error)
        }
    }
}

/// Verifies the selected native endpoint before reporting a restarted backend ready.
fn wait_for_backend_transport_ready(
    spawned: &mut SpawnedBackend,
    port: u16,
    transport: BackendTransport,
    pipe: &BackendPipeManager,
    shm: &BackendShmManager,
) -> Result<(), String> {
    let result = wait_for_backend_ready(spawned, port, BACKEND_READY_TIMEOUT, || false)
        .map_err(|error| error.message())
        .and_then(|_| {
            if transport == BackendTransport::Shm {
                shm.wait_ready(Duration::from_secs(10))
            } else {
                Ok(())
            }
        });
    if result.is_err() {
        spawned.terminate();
        match transport {
            BackendTransport::Pipe => {
                let _ = pipe.close_all();
            }
            BackendTransport::Shm => {
                let _ = shm.close_all();
            }
            BackendTransport::Websocket => {}
        }
    }
    result
}

/// Starts a managed backend with its Pipe listener enabled.
fn start_backend_pipe_detached(
    config: &UpdaterConfig,
    port: u16,
    pipe_name: &str,
    capture: Option<&Sender<RendererEvent>>,
) -> Result<SpawnedBackend, String> {
    let command = launch_backend_pipe_command(config, port, pipe_name);
    spawn_backend_detached(config, port, command, capture)
}

/// Spawns one prepared backend command and records its PID.
fn spawn_backend_detached(
    config: &UpdaterConfig,
    port: u16,
    mut command: baas_updater::environ::CommandSpec,
    capture: Option<&Sender<RendererEvent>>,
) -> Result<SpawnedBackend, String> {
    let pid_file = command
        .detached_pid_file
        .clone()
        .unwrap_or_else(|| backend_pid_path(config));
    command.detached_pid_file = Some(pid_file.clone());
    system_log(
        "INFO",
        "backend_process",
        format!(
            "Starting backend program={} args={:?} cwd={:?} port={port}",
            command.program.display(),
            command.args,
            command.cwd
        ),
    );
    let spawned = SpawnedBackend::spawn(&command, "restart-backend", "restart-backend", capture)?;
    system_log(
        "INFO",
        "backend_process",
        format!(
            "Backend process spawned pid={} pid_file={}",
            spawned.pid(),
            pid_file.display()
        ),
    );
    Ok(spawned)
}

/// Performs the stop backend pid file operation.
fn stop_backend_pid_file(
    pid_file: &Path,
    service_path: Option<&Path>,
) -> Result<(), String> {
    let Some(pid) = read_backend_pid(pid_file)? else {
        return Ok(());
    };
    #[cfg(windows)]
    {
        // Every launcher writes backend.pid after spawning the child.
        let recorded = fs::metadata(pid_file).and_then(|m| m.modified()).ok();
        kill_backend_pid(pid, service_path, recorded)?;
    }
    #[cfg(not(windows))]
    kill_backend_pid(pid, service_path)?;
    // The verification may take several seconds. Another client can have
    // launched a replacement backend while we were waiting.
    match read_backend_pid(pid_file)? {
        Some(current) if current != pid => {
            return Err("The backend restarted during shutdown. Retry the update.".into());
        }
        Some(_) => {
            let _ = fs::remove_file(pid_file);
        }
        None => {}
    }
    Ok(())
}

/// Returns the read backend pid result.
fn read_backend_pid(pid_file: &Path) -> Result<Option<u32>, String> {
    if !pid_file.exists() {
        return Ok(None);
    }
    let text = fs::read_to_string(pid_file).map_err(|error| error.to_string())?;
    let Some(first) = text.split_whitespace().next() else {
        let _ = fs::remove_file(pid_file);
        return Ok(None);
    };
    match first.parse::<u32>() {
        Ok(pid) if pid > 0 => Ok(Some(pid)),
        _ => {
            let _ = fs::remove_file(pid_file);
            Ok(None)
        }
    }
}

/// Handles the kill backend pid workflow.
#[cfg(target_os = "windows")]
fn kill_backend_pid(
    pid: u32,
    service_path: Option<&Path>,
    recorded: Option<SystemTime>,
) -> Result<(), String> {
    use std::os::windows::process::CommandExt;

    // The pid file can reference a backend that already exited, or a recycled
    // pid owned by an unrelated process or another BAAS installation. Only a
    // process whose command line still identifies this installation's backend
    // is terminated. Before killing, the whole process tree is snapshotted
    // (pid, creation time, executable); afterwards every snapshotted process
    // must be verifiably gone — a same-pid process created later counts as
    // pid reuse, not survival. If CIM is unavailable, .NET can still prove
    // the original PID is gone. Only CIM can authorize a stop. An incomplete
    // tree or failed liveness query always aborts the update.
    let script = windows_backend_kill_script(pid, service_path, recorded);
    let output = Command::new("powershell.exe")
        .args([
            "-NoLogo",
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            &script,
        ])
        .creation_flags(0x08000000)
        .output()
        .map_err(|error| error.to_string())?;
    let diagnostics = String::from_utf8_lossy(&output.stdout).trim().to_string();
    let code = output.status.code();
    if windows_stop_completed(code, &diagnostics) {
        if let Some(stale) = diagnostics
            .lines()
            .next()
            .filter(|s| s.starts_with("backend-stop: stale pid"))
        {
            system_log("INFO", "backend_process", stale);
        }
        return Ok(());
    }
    let stderr = windows_stop_stderr(&output.stderr);
    system_log(
        "WARNING",
        "backend_process",
        format!(
            "backend process pid={pid} stop verification failed (exit code {code:?}): stderr={stderr}; stdout={diagnostics}"
        ),
    );
    Err(windows_stop_error(pid, code, &diagnostics))
}

#[cfg(windows)]
const WINDOWS_STOP_COMPLETE: &str = "backend-stop: complete";

// A zero status alone cannot prove the script reached a safe return path.
#[cfg(windows)]
fn windows_stop_completed(code: Option<i32>, diagnostics: &str) -> bool {
    code == Some(0) && diagnostics.lines().last() == Some(WINDOWS_STOP_COMPLETE)
}

#[cfg(windows)]
fn windows_stop_stderr(bytes: &[u8]) -> String {
    // PowerShell may follow the error with a source excerpt containing local paths.
    String::from_utf8_lossy(bytes)
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or_default()
        .chars()
        .take(512)
        .collect()
}

#[cfg(windows)]
fn windows_stop_error(pid: u32, code: Option<i32>, diagnostics: &str) -> String {
    match code {
        Some(2) => format!(
            "backend process {pid} could not be verified (module initialization or process query failed); \
             check the system log and retry"
        ),
        Some(3) => format!(
            "backend process {pid} ownership could not be verified ({diagnostics}). Close the old backend and retry the update"
        ),
        Some(4) => format!(
            "backend process tree for pid {pid} is still running; close it and retry the update"
        ),
        _ => format!(
            "backend shutdown script failed for pid {pid}; check the system log and retry the update"
        ),
    }
}

// An unreadable directory on PSModulePath can abort command discovery. CimCmdlets
// itself needs Set-Alias from Utility, so load both inbox manifests in this order.
#[cfg(windows)]
const WINDOWS_STOP_IMPORTS: &str = r#"
    Import-Module "$PSHOME\Modules\Microsoft.PowerShell.Utility\Microsoft.PowerShell.Utility.psd1" -ErrorAction Stop;
    Import-Module "$PSHOME\Modules\CimCmdlets\CimCmdlets.psd1" -ErrorAction Stop;
"#;

/// Builds the PowerShell verification script used by `kill_backend_pid`.
///
/// A pure function so the fail-closed paths (query errors, snapshot cap) can
/// be regression-tested against a fake `Get-CimInstance` without touching the
/// real process table.
#[cfg(target_os = "windows")]
fn windows_backend_kill_script(
    pid: u32,
    service_path: Option<&Path>,
    recorded: Option<SystemTime>,
) -> String {
    // Only discard ambiguous stale records. Timing never authorizes a kill.
    // Allow two seconds for coarse filesystem timestamps and CIM rounding.
    let recorded_ms = recorded
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map(|elapsed| elapsed.as_millis().to_string())
        .unwrap_or_else(|| "$null".into());
    let check_stale = r#"
        function Exit-IfReused($created) {
            if ($null -ne $recordedMs -and $created -is [datetime]) {
                $createdMs = ([DateTimeOffset]$created).ToUnixTimeMilliseconds()
                if ($createdMs -gt ($recordedMs + 2000)) {
                    [Console]::Out.WriteLine("backend-stop: stale pid=$targetPid createdMs=$createdMs recordedMs=$recordedMs")
                    Complete-BackendStop
                }
            }
        }
    "#;
    let ownership = if let Some(path) = service_path {
        let expected = path.to_string_lossy().replace('\'', "''");
        format!(
            r#"if ([string]::IsNullOrWhiteSpace($cmdline)) {{
                   Exit-IfReused $process.CreationDate;
                   Write-Output 'backend-stop: command line unavailable'; exit 3
               }};
               $parsed = [regex]::Match($cmdline, '^(?:"[^"]+"|\S+)\s+(?:"(?<entry>[^"]+)"|(?<entry>\S+))\s+--host(?:\s|$)');
               if (-not $parsed.Success) {{ Complete-BackendStop }};
               $entry = $parsed.Groups['entry'].Value;
               if ([IO.Path]::GetFileName($entry) -ine 'main.service.py') {{ Complete-BackendStop }};
               if ($entry -notmatch '^(?:[a-z]:[\\/]|[\\/]{{2}})') {{
                   Exit-IfReused $process.CreationDate;
                   Write-Output 'backend-stop: backend entry has a relative path'; exit 3
               }};
               try {{ $actual = [IO.Path]::GetFullPath($entry) }} catch {{ Write-Output $_.Exception.Message; exit 3 }};
               if (-not [string]::Equals($actual, [IO.Path]::GetFullPath('{expected}'), [StringComparison]::OrdinalIgnoreCase)) {{ Complete-BackendStop }};"#
        )
    } else {
        "if ($cmdline -notlike '*main.service.py*') { Complete-BackendStop };".into()
    };
    format!(
        "$targetPid = {pid}; \
         $recordedMs = {recorded_ms}; \
         $ErrorActionPreference = 'Stop'; \
         function Complete-BackendStop {{ [Console]::Out.WriteLine('{WINDOWS_STOP_COMPLETE}'); exit 0 }}; \
         {check_stale} \
         try {{ \
             $stage = 'module initialization'; \
             {WINDOWS_STOP_IMPORTS} \
             $stage = 'process query'; \
             $process = Get-CimInstance Win32_Process -Filter \"ProcessId = $targetPid\"; \
         }} catch {{ \
             $reason = $_.Exception.Message; \
             try {{ \
                 $candidate = [Diagnostics.Process]::GetProcessById($targetPid); \
             }} catch [ArgumentException] {{ Complete-BackendStop }} catch {{ $candidate = $null }}; \
             if ($null -ne $candidate) {{ \
                 try {{ Exit-IfReused $candidate.StartTime }} catch {{}}; \
             }}; \
             [Console]::Error.WriteLine(\"backend-stop: $stage failed: \" + $reason); \
             exit 2; \
         }}; \
         if ($null -eq $process) {{ Complete-BackendStop }}; \
         $cmdline = [string]$process.CommandLine; \
         {ownership} \
         $snapshot = @($process); \
         $enumIncomplete = $false; \
         try {{ \
             $pending = New-Object System.Collections.Queue; \
             $pending.Enqueue($targetPid); \
             while ($pending.Count -gt 0) {{ \
                 if ($snapshot.Count -ge 256) {{ \
                     $enumIncomplete = $true; \
                     break; \
                 }}; \
                 $parent = $pending.Dequeue(); \
                 foreach ($child in (Get-CimInstance Win32_Process -Filter \"ParentProcessId = $parent\" -ErrorAction Stop)) {{ \
                     $snapshot += $child; \
                     $pending.Enqueue($child.ProcessId); \
                 }}; \
             }}; \
         }} catch {{ \
             Write-Output (\"backend-stop: tree enumeration failed: \" + $_.Exception.Message); \
             exit 2; \
         }}; \
         if ($enumIncomplete) {{ \
             Write-Output (\"backend-stop: process tree exceeded the 256-entry snapshot cap; full verification is not possible\"); \
             exit 2; \
         }}; \
         foreach ($entry in $snapshot) {{ \
             Write-Output (\"backend-stop: tracked pid=\" + $entry.ProcessId + \" exe=\" + $entry.ExecutablePath); \
         }}; \
         taskkill.exe /PID $targetPid /T /F | Out-Null; \
         $deadline = (Get-Date).AddSeconds(10); \
         while ($true) {{ \
             $allGone = $true; \
             try {{ \
                 foreach ($entry in $snapshot) {{ \
                     $live = Get-CimInstance Win32_Process -Filter (\"ProcessId = \" + $entry.ProcessId) -ErrorAction Stop; \
                     if ($null -ne $live -and [datetime]$live.CreationDate -eq [datetime]$entry.CreationDate) {{ \
                         $allGone = $false; \
                         Write-Output (\"backend-stop: still alive pid=\" + $entry.ProcessId); \
                     }}; \
                 }}; \
             }} catch {{ \
                 Write-Output (\"backend-stop: liveness query failed: \" + $_.Exception.Message); \
                 exit 2; \
             }}; \
             if ($allGone) {{ Complete-BackendStop }}; \
             if ((Get-Date) -ge $deadline) {{ exit 4 }}; \
             Start-Sleep -Milliseconds 250; \
         }}"
    )
}

/// Handles the kill backend pid workflow.
#[cfg(not(target_os = "windows"))]
fn kill_backend_pid(pid: u32, service_path: Option<&Path>) -> Result<(), String> {
    // A zombie has exited, even if its parent has not reaped it. A
    // portable backend launched by a previous version can have an ambiguous
    // relative path. Do not update while that recorded process is still live.
    let ownership = if service_path.is_some() {
        r#"case "$cmdline" in
             *" $1 --host "*) ;;
             *" ./main.service.py --host "*|*" main.service.py --host "*) exit 3 ;;
             *) exit 0 ;;
           esac;"#
    } else {
        r#"case "$cmdline" in *main.service.py*) ;; *) exit 0 ;; esac;"#
    };
    let script = format!(
        "cmdline=$(ps -p {pid} -o command= 2>/dev/null); \
         {ownership} \
         caller_pgid=$(ps -p \"$2\" -o pgid= 2>/dev/null | tr -d ' '); \
         sh_pgid=$(ps -p $$ -o pgid= 2>/dev/null | tr -d ' '); \
         target_pgid=$(ps -p {pid} -o pgid= 2>/dev/null | tr -d ' '); \
         if [ -n \"$target_pgid\" ] && [ \"$target_pgid\" = \"{pid}\" ] \
            && [ -n \"$caller_pgid\" ] && [ \"$target_pgid\" != \"$caller_pgid\" ] \
            && [ \"$target_pgid\" != \"$sh_pgid\" ]; then \
             use_pgid=1; \
         else \
             use_pgid=0; \
         fi; \
         backend_alive() {{ \
             stat=$(ps -p {pid} -o stat= 2>/dev/null); \
             if [ -n \"$stat\" ]; then \
                 case \"$stat\" in Z*) ;; *) return 0 ;; esac; \
             fi; \
             if [ \"$use_pgid\" = 1 ]; then \
                 live=$(ps -A -o pgid=,stat= 2>/dev/null | while read -r g s; do \
                     [ \"$g\" = \"$target_pgid\" ] || continue; \
                     [ \"${{s#Z}}\" != \"$s\" ] && continue; \
                     printf alive; \
                     break; \
                 done); \
                 [ -n \"$live\" ] && return 0; \
             fi; \
             return 1; \
         }}; \
         signal_backend() {{ \
             if [ \"$use_pgid\" = 1 ]; then \
                 kill -\"$1\" -\"$target_pgid\" >/dev/null 2>&1 || true; \
             fi; \
             kill -\"$1\" {pid} >/dev/null 2>&1 || true; \
         }}; \
         signal_backend TERM; \
         n=0; while [ $n -lt 3 ] && backend_alive; do sleep 1; n=$((n+1)); done; \
         if backend_alive; then \
             signal_backend KILL; \
             n=0; while [ $n -lt 2 ] && backend_alive; do sleep 1; n=$((n+1)); done; \
         fi; \
         if backend_alive; then exit 1; fi; \
         exit 0"
    );
    let output = Command::new("sh")
        .args(["-c", &script, "baas-backend-stop"])
        .arg(service_path.unwrap_or_else(|| Path::new("")))
        .arg(std::process::id().to_string())
        .output()
        .map_err(|error| error.to_string())?;
    if output.status.success() {
        return Ok(());
    }
    let diagnostics = String::from_utf8_lossy(&output.stderr).trim().to_string();
    system_log(
        "WARNING",
        "backend_process",
        format!(
            "backend process pid={pid} stop verification failed (exit code {:?}): {diagnostics}",
            output.status.code()
        ),
    );
    if output.status.code() == Some(3) {
        return Err(format!(
            "backend process {pid} ownership could not be verified. Close the old backend and retry the update"
        ));
    }
    Err(format!(
        "backend process {pid} is still running; close it and retry the update"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desktop_shutdown_blocks_late_recovery_but_allows_repeated_cleanup() {
        let manager = BackendProcessManager::default();
        assert!(manager.ensure_running().is_ok());
        manager.begin_shutdown();
        assert!(manager.ensure_running().is_err());
        let late = BackendInstance {
            pid_file: "unused.pid".into(),
            service_path: "main.service.py".into(),
        };
        assert!(manager.remember_instance(&late).is_err());
        assert!(manager.instances.lock().unwrap().is_empty());
        manager.stop_all().unwrap();
        manager.begin_shutdown();
        manager.stop_all().unwrap();
        assert!(manager.ensure_running().is_err());
    }

    /// Handles the detects existing non empty root workflow.
    #[test]
    fn detects_existing_non_empty_root() {
        let dir = tempfile::tempdir().unwrap();
        assert!(!path_exists_non_empty(dir.path()));
        fs::write(dir.path().join("marker.txt"), "ok").unwrap();
        assert!(path_exists_non_empty(dir.path()));
    }

    fn write_test_executable(path: &Path) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(path, "#!/bin/sh\nexit 0\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mut permissions = fs::metadata(path).unwrap().permissions();
            permissions.set_mode(0o755);
            fs::set_permissions(path, permissions).unwrap();
        }
    }

    #[test]
    fn macos_adb_discovery_prefers_path_hit_over_fallbacks() {
        let dir = tempfile::tempdir().unwrap();
        let path_bin = dir.path().join("path-bin");
        let path_adb = path_bin.join("adb");
        let fallback_adb = dir.path().join("homebrew/bin/adb");
        write_test_executable(&path_adb);
        write_test_executable(&fallback_adb);

        let path_env = std::env::join_paths([&path_bin]).unwrap();
        let found = discover_macos_adb(Some(path_env.as_os_str()), &[fallback_adb]);
        assert_eq!(found, Some(path_adb));
    }

    #[test]
    fn macos_adb_discovery_falls_back_when_path_lacks_adb() {
        let dir = tempfile::tempdir().unwrap();
        let minimal_path_bin = dir.path().join("usr-bin");
        fs::create_dir_all(&minimal_path_bin).unwrap();
        let dir_adb = dir.path().join("dir-entry/adb");
        fs::create_dir_all(&dir_adb).unwrap();
        let missing_adb = dir.path().join("missing/adb");
        let mumu_adb = dir.path().join(
            "Applications/MuMuPlayer.app/Contents/MacOS/MuMuEmulator.app/Contents/MacOS/tools/adb",
        );
        write_test_executable(&mumu_adb);

        let mut fallbacks = vec![dir_adb, missing_adb];
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let non_exec_adb = dir.path().join("non-exec/adb");
            fs::create_dir_all(non_exec_adb.parent().unwrap()).unwrap();
            fs::write(&non_exec_adb, "not executable").unwrap();
            fs::set_permissions(&non_exec_adb, fs::Permissions::from_mode(0o644)).unwrap();
            fallbacks.push(non_exec_adb);
        }
        fallbacks.push(mumu_adb.clone());

        let path_env = std::env::join_paths([&minimal_path_bin]).unwrap();
        let found = discover_macos_adb(Some(path_env.as_os_str()), &fallbacks);
        assert_eq!(found, Some(mumu_adb));
    }

    #[test]
    fn macos_adb_fallback_candidates_cover_homebrew_sdk_and_mumu() {
        let candidates = macos_adb_fallback_candidates(
            Some(Path::new("/Users/tester")),
            Some(Path::new("/opt/android-sdk")),
            Some(Path::new("/opt/android-sdk-alt")),
        );
        assert_eq!(candidates[0], PathBuf::from("/opt/homebrew/bin/adb"));
        assert_eq!(candidates[1], PathBuf::from("/usr/local/bin/adb"));
        assert!(candidates.contains(&PathBuf::from("/opt/android-sdk/platform-tools/adb")));
        assert!(candidates.contains(&PathBuf::from("/opt/android-sdk-alt/platform-tools/adb")));
        assert!(candidates.contains(&PathBuf::from(
            "/Users/tester/Library/Android/sdk/platform-tools/adb"
        )));
        assert!(candidates.contains(&PathBuf::from(
            "/Applications/MuMuPlayer.app/Contents/MacOS/MuMuEmulator.app/Contents/MacOS/tools/adb"
        )));
        assert!(candidates.contains(&PathBuf::from(
            "/Users/tester/Applications/MuMuPlayer.app/Contents/MacOS/MuMuEmulator.app/Contents/MacOS/tools/adb"
        )));
    }

    /// Returns the parses non empty path only result.
    #[test]
    fn parses_non_empty_path_only() {
        assert_eq!(non_empty_path(""), None);
        assert_eq!(non_empty_path("   "), None);
        assert_eq!(non_empty_path("D:/BAAS"), Some(PathBuf::from("D:/BAAS")));
    }

    /// Handles malformed setup.toml recovery for desktop startup.
    #[test]
    fn load_config_recovers_malformed_setup_toml() {
        let dir = tempfile::tempdir().unwrap();
        let config_path = dir.path().join("setup.toml");
        fs::write(&config_path, "[repositories]\nmain_sources = []\nies]\n").unwrap();

        let manager = load_config_recovering_invalid(config_path.clone()).unwrap();

        assert!(config_path.exists());
        assert_eq!(manager.config, UpdaterConfig::default());
        let backups = fs::read_dir(dir.path())
            .unwrap()
            .filter_map(Result::ok)
            .filter(|entry| {
                entry
                    .file_name()
                    .to_string_lossy()
                    .starts_with("setup.toml.invalid-")
            })
            .collect::<Vec<_>>();
        assert_eq!(backups.len(), 1);
    }

    /// Returns the derives macos install root next to app bundle result.
    #[test]
    fn derives_macos_install_root_next_to_app_bundle() {
        let exe = Path::new("/Applications/Blue Archive Auto Script.app/Contents/MacOS/baas");
        assert_eq!(
            macos_app_adjacent_install_path_from_exe(exe),
            Some(PathBuf::from("/Applications/BAAS"))
        );

        assert_eq!(
            macos_app_adjacent_install_path_from_exe(Path::new("/tmp/baas")),
            None
        );
    }

    /// A missing or malformed backend pid file must not fail the stop
    /// operation: the managed backend is simply not running (or was already
    /// reaped), and the stale file is cleaned up.
    #[test]
    fn stop_backend_pid_file_tolerates_missing_and_malformed_files() {
        let dir = tempfile::tempdir().unwrap();
        let pid_file = dir.path().join("backend.pid");
        stop_backend_pid_file(&pid_file, None).unwrap();
        assert!(!pid_file.exists());

        fs::write(&pid_file, "not-a-pid").unwrap();
        stop_backend_pid_file(&pid_file, None).unwrap();
        assert!(!pid_file.exists());

        fs::write(&pid_file, "   ").unwrap();
        stop_backend_pid_file(&pid_file, None).unwrap();
        assert!(!pid_file.exists());
    }

    /// Counts live child processes of `parent` through the Windows process
    /// table, polling briefly so a freshly spawned tree is not missed.
    #[cfg(target_os = "windows")]
    fn wait_tree_children(parent: u32, at_least: Option<usize>) -> usize {
        use std::os::windows::process::CommandExt;
        let script = format!(
            "{WINDOWS_STOP_IMPORTS} @(Get-CimInstance Win32_Process -Filter \"ParentProcessId = {parent}\").Count"
        );
        let mut last = 0;
        for _ in 0..40 {
            let output = std::process::Command::new("powershell.exe")
                .args([
                    "-NoLogo",
                    "-NoProfile",
                    "-NonInteractive",
                    "-Command",
                    &script,
                ])
                .creation_flags(0x08000000)
                .output();
            if let Ok(output) = output {
                let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
                if let Ok(count) = text.parse::<usize>() {
                    last = count;
                    match at_least {
                        Some(want) if count >= want => return count,
                        None if count == 0 => return 0,
                        _ => {}
                    }
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        last
    }

    /// Single-shot child count for `parent`; a failed process-table query
    /// fails the assertion instead of masking a survivor.
    #[cfg(target_os = "windows")]
    fn tree_children_count(parent: u32) -> usize {
        use std::os::windows::process::CommandExt;
        let output = std::process::Command::new("powershell.exe")
            .args([
                "-NoLogo",
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                &format!(
                    "{WINDOWS_STOP_IMPORTS} @(Get-CimInstance Win32_Process -Filter \"ParentProcessId = {parent}\").Count"
                ),
            ])
            .creation_flags(0x08000000)
            .output();
        match output {
            Ok(output) => String::from_utf8_lossy(&output.stdout)
                .trim()
                .parse::<usize>()
                .unwrap_or(usize::MAX),
            Err(_) => usize::MAX,
        }
    }

    /// The managed backend tree must actually disappear before callers
    /// replace installation files. The dummy batch mimics the backend command
    /// line so the ownership guard accepts it, and spawns a child process
    /// that taskkill /T has to reach.
    #[cfg(target_os = "windows")]
    #[test]
    fn kill_backend_pid_terminates_the_managed_tree() {
        let dir = tempfile::tempdir().unwrap();
        let script = dir.path().join("main.service.py.cmd");
        fs::write(
            &script,
            "@echo off\r\nstart \"\" /b cmd.exe /c \"ping -n 30 127.0.0.1 >nul\"\r\nping -n 30 127.0.0.1 >nul\r\n",
        )
        .unwrap();
        let mut command = std::process::Command::new("cmd.exe");
        command.args(["/c", script.to_str().unwrap()]);
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
        let mut child = command.spawn().unwrap();
        let pid = child.id();
        assert!(
            wait_tree_children(pid, Some(1)) >= 1,
            "dummy backend did not spawn a child process"
        );

        let result = kill_backend_pid(pid, None, None);
        // Record the actual tree state BEFORE any fallback cleanup so the
        // cleanup cannot mask a failed kill.
        let survivors = tree_children_count(pid);
        let _ = std::process::Command::new("taskkill.exe")
            .args(["/PID", &pid.to_string(), "/T", "/F"])
            .creation_flags(0x08000000)
            .status();
        let _ = child.wait();

        result.unwrap();
        assert_eq!(survivors, 0, "the backend tree survived the kill");
    }

    /// A backend that already exited must not fail the stop: the ownership
    /// guard cannot match a gone process, and the caller still removes the
    /// stale pid file.
    #[test]
    fn kill_backend_pid_accepts_an_already_exited_process() {
        #[cfg(target_os = "windows")]
        let mut command = {
            let mut c = std::process::Command::new("cmd.exe");
            c.args(["/c", "exit 0 # main.service.py"]);
            c
        };
        #[cfg(not(target_os = "windows"))]
        let mut command = {
            let mut c = std::process::Command::new("sh");
            c.args(["-c", "exit 0 # main.service.py"]);
            c
        };
        let mut child = command.spawn().unwrap();
        let pid = child.id();
        let _ = child.wait();
        // The process is gone by now; the stop must still succeed.
        #[cfg(windows)]
        kill_backend_pid(pid, None, None).unwrap();
        #[cfg(not(windows))]
        kill_backend_pid(pid, None).unwrap();
    }

    /// A responsive backend is terminated promptly and the stop succeeds.
    /// The dummy keeps the ownership marker in its command line while alive;
    /// its forked sleep exits on its own within seconds.
    #[cfg(not(target_os = "windows"))]
    #[test]
    fn kill_backend_pid_terminates_responsive_process() {
        let mut child = std::process::Command::new("sh")
            .args(["-c", "sleep 5; exit 0 # main.service.py"])
            .spawn()
            .unwrap();
        let pid = child.id();
        let result = kill_backend_pid(pid, None);
        let _ = std::process::Command::new("sh")
            .args(["-c", &format!("kill -KILL {pid} >/dev/null 2>&1 || true")])
            .status();
        let _ = child.wait();
        result.unwrap();
    }

    /// A backend that ignores TERM must still be force-terminated within the
    /// bounded budget instead of leaving the stop unreported.
    #[cfg(not(target_os = "windows"))]
    #[test]
    fn kill_backend_pid_force_terminates_unresponsive_process() {
        let mut child = std::process::Command::new("sh")
            .args(["-c", "trap '' TERM; while true; do sleep 1; done # main.service.py"])
            .spawn()
            .unwrap();
        let pid = child.id();
        let result = kill_backend_pid(pid, None);
        let _ = std::process::Command::new("sh")
            .args(["-c", &format!("kill -KILL {pid} >/dev/null 2>&1 || true")])
            .status();
        let _ = child.wait();
        result.unwrap();
    }

    /// When a backend runs in its own isolated Unix process group, stopping
    /// it must terminate grandchildren (such as `BAAS_ocr_server`) even when
    /// the parent exits immediately on SIGTERM and the grandchild ignores it.
    #[cfg(unix)]
    #[test]
    fn kill_backend_pid_terminates_isolated_process_group_including_grandchild() {
        use std::io::{BufRead, BufReader};
        use std::os::unix::process::CommandExt;

        let mut command = std::process::Command::new("sh");
        command
            .args([
                "-c",
                "sh -c \"trap '' TERM; while true; do sleep 1; done\" & \
                 gc=$!; \
                 trap 'exit 0' TERM; \
                 printf '%s\\n' \"$gc\"; \
                 while true; do sleep 1; done # main.service.py",
            ])
            .stdout(Stdio::piped())
            .process_group(0);
        let mut child = command.spawn().unwrap();
        let pid = child.id();
        let mut line = String::new();
        BufReader::new(child.stdout.take().unwrap())
            .read_line(&mut line)
            .unwrap();
        let grandchild_pid = line
            .trim()
            .parse::<u32>()
            .unwrap_or_else(|error| panic!("invalid grandchild pid {line:?}: {error}"));

        let result = kill_backend_pid(pid, None);
        let grandchild_alive = std::process::Command::new("kill")
            .args(["-0", &grandchild_pid.to_string()])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|status| status.success())
            .unwrap_or(false);
        let _ = std::process::Command::new("sh")
            .args([
                "-c",
                &format!("kill -KILL -{pid} {pid} {grandchild_pid} >/dev/null 2>&1 || true"),
            ])
            .status();
        let _ = child.wait();

        result.unwrap();
        assert!(
            !grandchild_alive,
            "grandchild pid {grandchild_pid} in backend pgid {pid} survived kill_backend_pid"
        );
    }

    /// Encodes `text` as UTF-16LE base64 for PowerShell `-EncodedCommand`.
    #[cfg(target_os = "windows")]
    fn base64_encode_utf16(text: &str) -> String {
        const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut bytes = Vec::with_capacity(text.len() * 2);
        for unit in text.encode_utf16() {
            bytes.extend_from_slice(&unit.to_le_bytes());
        }
        let mut out = String::with_capacity((bytes.len() + 2) / 3 * 4);
        for chunk in bytes.chunks(3) {
            let b0 = u32::from(chunk[0]);
            let b1 = u32::from(chunk.get(1).copied().unwrap_or(0));
            let b2 = u32::from(chunk.get(2).copied().unwrap_or(0));
            let triple = (b0 << 16) | (b1 << 8) | b2;
            out.push(ALPHABET[((triple >> 18) & 63) as usize] as char);
            out.push(ALPHABET[((triple >> 12) & 63) as usize] as char);
            if chunk.len() > 1 {
                out.push(ALPHABET[((triple >> 6) & 63) as usize] as char);
            } else {
                out.push('=');
            }
            if chunk.len() > 2 {
                out.push(ALPHABET[(triple & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
        out
    }

    /// Runs `composed` (fake cmdlet prelude + generated kill script) inside a
    /// child PowerShell via `-EncodedCommand`, returning its exit code and
    /// stdout. The fake prelude replaces `Get-CimInstance` and shadows
    /// `taskkill.exe`, so the fail-closed paths are exercised without
    /// touching the real process table.
    #[cfg(target_os = "windows")]
    fn run_kill_script_with_fake_cim(composed: &str) -> (i32, String) {
        let output = run_windows_stop_script(composed);
        (
            output.status.code().unwrap_or(-1),
            String::from_utf8_lossy(&output.stdout).trim().to_string(),
        )
    }

    #[cfg(windows)]
    fn run_windows_stop_script(composed: &str) -> std::process::Output {
        use std::os::windows::process::CommandExt;
        let encoded = base64_encode_utf16(composed);
        std::process::Command::new("powershell.exe")
            .args([
                "-NoLogo",
                "-NoProfile",
                "-NonInteractive",
                "-EncodedCommand",
                &encoded,
            ])
            .creation_flags(0x08000000)
            .output()
            .unwrap()
    }

    #[cfg(windows)]
    #[test]
    fn windows_stop_loads_inbox_commands_without_autodiscovery() {
        let output = run_windows_stop_script(&format!(
            r#"$PSModuleAutoLoadingPreference = 'None'; $ErrorActionPreference = 'Stop';
               {WINDOWS_STOP_IMPORTS}
               $null = Get-Command Get-CimInstance, Write-Output, New-Object, Get-Date, Start-Sleep;
               Write-Output 'ready'"#
        ));
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "ready");
    }

    #[cfg(windows)]
    #[test]
    fn windows_stop_import_failure_preserves_stale_pid_fallback() {
        let fake = "$PSModuleAutoLoadingPreference = 'None'; \
                    function global:Import-Module { throw 'blocked import' }; \
                    function global:Get-CimInstance { exit 98 }; \
                    function global:taskkill.exe { exit 99 }; ";
        for (recorded, expected) in [(None, 2), (Some(UNIX_EPOCH), 0)] {
            let script = windows_backend_kill_script(std::process::id(), None, recorded);
            let output = run_windows_stop_script(&format!("{fake}{script}"));
            assert_eq!(output.status.code(), Some(expected));
            if expected == 2 {
                assert!(output.stdout.is_empty());
                assert!(windows_stop_stderr(&output.stderr)
                    .contains("module initialization failed: blocked import"));
            } else {
                assert!(String::from_utf8_lossy(&output.stdout).contains("stale pid="));
            }
        }
    }

    #[cfg(windows)]
    #[test]
    fn windows_stop_distinguishes_script_errors_from_timeout() {
        for code in [Some(0), Some(1), Some(99), None] {
            assert!(windows_stop_error(42, code, "").contains("script failed"));
        }
        assert!(windows_stop_error(42, Some(4), "").contains("still running"));
        assert_eq!(windows_stop_stderr(b"\r\nerror\r\nscript excerpt"), "error");
        assert_eq!(windows_stop_stderr(&[b'x'; 600]).len(), 512);
    }

    #[cfg(windows)]
    #[test]
    fn windows_stop_requires_explicit_completion() {
        assert!(!windows_stop_completed(Some(0), ""));
        assert!(!windows_stop_completed(
            Some(0),
            "backend-stop: tracked pid=42"
        ));
        assert!(!windows_stop_completed(Some(1), WINDOWS_STOP_COMPLETE));
        let script = windows_backend_kill_script(424242, None, None);
        let fake = "function global:Get-CimInstance { return $null }; function global:taskkill.exe { exit 99 }; ";
        let (code, output) = run_kill_script_with_fake_cim(&format!("{fake}{script}"));
        assert!(
            windows_stop_completed(Some(code), &output),
            "{code}: {output}"
        );
    }

    #[cfg(windows)]
    #[test]
    fn windows_stop_timeout_requires_a_live_snapshot_entry() {
        let fake = r#"function global:Get-CimInstance {
            param($ClassName, $Filter, $ErrorAction)
            if ($Filter -like 'ParentProcessId*') { return }
            [PSCustomObject]@{ProcessId=424242; CommandLine='python main.service.py'; CreationDate=[datetime]'2026-01-01'}
        }; function global:taskkill.exe {}; "#;
        let script = windows_backend_kill_script(424242, None, None)
            .replace("AddSeconds(10)", "AddSeconds(0)");
        let (code, output) = run_kill_script_with_fake_cim(&format!("{fake}{script}"));
        assert_eq!(code, 4, "{output}");
        assert!(output.contains("still alive pid=424242"), "{output}");
    }

    #[cfg(windows)]
    #[test]
    fn windows_stop_uses_live_start_time_when_cim_fails_without_killing() {
        let fake = "function global:Get-CimInstance { throw 'CIM unavailable' }; \
                    function global:taskkill.exe { exit 99 }; ";
        let path = Path::new(r"C:\BAAS\main.service.py");
        // The test process is alive. Only a record predating it can be discarded.
        for (recorded, expected) in [(Some(UNIX_EPOCH), 0), (Some(SystemTime::now()), 2), (None, 2)] {
            let script = windows_backend_kill_script(std::process::id(), Some(path), recorded);
            let (code, output) = run_kill_script_with_fake_cim(&format!("{fake}{script}"));
            assert_eq!(code, expected, "{output}");
            assert_eq!(output.contains("stale pid="), expected == 0);
        }
    }

    #[cfg(windows)]
    #[test]
    fn windows_stop_discards_only_demonstrably_stale_ambiguous_pids() {
        let service = Path::new(r"C:\BAAS\main.service.py");
        let recorded = Some(UNIX_EPOCH + Duration::from_secs(1_700_000_000));
        let relative = r"python .\main.service.py --host 127.0.0.1";
        for (cmd, offset, timestamp, expected) in [
            ("", Some(3), recorded, 0),
            (relative, Some(60), recorded, 0),
            ("", Some(2), recorded, 3),
            (relative, Some(-1), recorded, 3),
            ("", None, recorded, 3),
            ("", Some(60), None, 3),
        ] {
            let created = offset
                .map(|secs| {
                    format!(
                        "[DateTimeOffset]::FromUnixTimeSeconds({}).LocalDateTime",
                        1_700_000_000 + secs
                    )
                })
                .unwrap_or_else(|| "$null".into());
            let fake = format!(
                "function global:Get-CimInstance {{ \
                    [PSCustomObject]@{{ ProcessId = 1092; CommandLine = '{cmd}'; CreationDate = {created} }} \
                 }}; function global:taskkill.exe {{ exit 99 }}; "
            );
            let script = windows_backend_kill_script(1092, Some(service), timestamp);
            let (code, output) = run_kill_script_with_fake_cim(&format!("{fake}{script}"));
            assert_eq!(code, expected, "{cmd} {offset:?}: {output}");
            assert_eq!(output.contains("stale pid=1092"), expected == 0);
            assert!(!output.contains("tracked pid="));
        }
    }

    #[cfg(windows)]
    #[test]
    fn windows_stop_matches_the_full_service_entry() {
        let service_path = Path::new(r"C:\BAAS's Install\main.service.py");
        let script = windows_backend_kill_script(424242, Some(service_path), None);
        for (cmdline, expected_code, tracked) in [
            (r#""C:\Program Files\Python\python.exe" "c:/BAAS's Install/main.service.py" --host 127.0.0.1"#, 0, true),
            (r#"python "C:\BAAS's Install backup\main.service.py" --host 127.0.0.1"#, 0, false),
            (r#"python .\main.service.py --host 127.0.0.1"#, 3, false),
            (r#"python C:\Other\worker.py --host 127.0.0.1 --arg "C:\BAAS's Install\main.service.py""#, 0, false),
        ] {
            let fake = format!(
                "$script:queries = 0; \
                 function global:Get-CimInstance {{ \
                   param($ClassName, $Filter, $ErrorAction) \
                   $script:queries += 1; \
                   if ($script:queries -eq 1) {{ \
                     return [PSCustomObject]@{{ ProcessId = 424242; CommandLine = '{}'; CreationDate = Get-Date; ExecutablePath = 'C:/py.exe' }} \
                   }}; \
                 }}; \
                 function global:taskkill.exe {{}}; ",
                cmdline.replace('\'', "''"),
            );
            let (code, output) = run_kill_script_with_fake_cim(&format!("{fake}{script}"));
            assert_eq!(code, expected_code, "{cmdline}: {output}");
            assert_eq!(output.contains("tracked pid="), tracked, "{cmdline}: {output}");
        }
    }

    /// Fail-closed regression: a child-enumeration query failure must abort
    /// with exit code 2 instead of reading the empty result as "no children"
    /// and reporting a verified stop.
    #[cfg(target_os = "windows")]
    #[test]
    fn kill_backend_script_exits_two_when_tree_enumeration_fails() {
        let pid = 424242_u32;
        let script = windows_backend_kill_script(pid, None, None);
        let fake = "$script:queries = 0; function global:Get-CimInstance { param($ClassName, $Filter, $ErrorAction) $script:queries += 1; if ($script:queries -eq 1) { return [PSCustomObject]@{ ProcessId = __PID__; CommandLine = 'python main.service.py'; CreationDate = '20261208000000.000000+000'; ExecutablePath = 'C:/py.exe' }; }; throw 'simulated enumeration failure'; }; function global:taskkill.exe { Write-Output 'simulated-taskkill' }; "
            .replace("__PID__", &pid.to_string());
        let (code, output) = run_kill_script_with_fake_cim(&format!("{fake}{script}"));
        assert_eq!(
            code, 2,
            "enumeration failure must not report success: {output}"
        );
        assert!(output.contains("tree enumeration failed"), "{output}");
        // The script must abort before killing or tracking anything.
        assert!(!output.contains("tracked pid="), "{output}");
    }

    /// Fail-closed regression: a liveness-verification query failure must
    /// abort with exit code 2 instead of reading the empty result as "gone".
    #[cfg(target_os = "windows")]
    #[test]
    fn kill_backend_script_exits_two_when_liveness_query_fails() {
        let pid = 424242_u32;
        let script = windows_backend_kill_script(pid, None, None);
        let fake = "$script:queries = 0; function global:Get-CimInstance { param($ClassName, $Filter, $ErrorAction) $script:queries += 1; if ($script:queries -eq 1) { return [PSCustomObject]@{ ProcessId = __PID__; CommandLine = 'python main.service.py'; CreationDate = '20261208000000.000000+000'; ExecutablePath = 'C:/py.exe' }; }; if ($Filter -like '*ParentProcessId = __PID__*') { return [PSCustomObject]@{ ProcessId = 434343; CommandLine = 'child'; CreationDate = '20261208000000.000000+000'; ExecutablePath = 'C:/child.exe' }; }; if ($Filter -like '*ParentProcessId*') { return $null; }; throw 'simulated liveness query failure'; }; function global:taskkill.exe { Write-Output 'simulated-taskkill' }; "
            .replace("__PID__", &pid.to_string());
        let (code, output) = run_kill_script_with_fake_cim(&format!("{fake}{script}"));
        assert_eq!(
            code, 2,
            "liveness query failure must not report success: {output}"
        );
        assert!(output.contains("liveness query failed"), "{output}");
        // Enumeration succeeded (the tree was tracked) before the failure.
        assert!(output.contains("tracked pid="), "{output}");
    }

    /// The 256-entry snapshot cap must not silently truncate verification:
    /// reaching the cap with nodes still pending reports exit code 2.
    #[cfg(target_os = "windows")]
    #[test]
    fn kill_backend_script_reports_incomplete_snapshot_at_cap() {
        let script = windows_backend_kill_script(424242, None, None);
        let fake = "$script:queries = 0; function global:Get-CimInstance { param($ClassName, $Filter, $ErrorAction) $script:queries += 1; if ($script:queries -eq 1) { return [PSCustomObject]@{ ProcessId = 424242; CommandLine = 'python main.service.py'; CreationDate = '20261208000000.000000+000'; ExecutablePath = 'C:/py.exe' }; }; if ($Filter -like '*ParentProcessId = 424242*') { return 500000..500299 | ForEach-Object { [PSCustomObject]@{ ProcessId = $_; CommandLine = 'c'; CreationDate = '20261208000000.000000+000'; ExecutablePath = 'C:/c.exe' } }; }; return $null; }; function global:taskkill.exe { Write-Output 'simulated-taskkill' }; ";
        let (code, output) = run_kill_script_with_fake_cim(&format!("{fake}{script}"));
        assert_eq!(
            code, 2,
            "an incomplete snapshot must not report success: {output}"
        );
        assert!(output.contains("snapshot cap"), "{output}");
        assert!(!output.contains("tracked pid="), "{output}");
    }
}
