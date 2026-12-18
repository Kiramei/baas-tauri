use crate::client_update::{Package, PackageError, Release, copy_verified_apk, public_key};
use crate::system_log;
use crate::update_query::{QueryDeadline, QueryProbeLease, QueryProbeScope, UpdateQuery};
use crate::updater::{
    AndroidTerminalSnapshot, AndroidUpdaterTermManager, AndroidWorkflowAbortReport,
    AndroidWorkflowAbortRequest, android_repository_local_sha, android_repository_remote_sha,
};
use baas_updater::client_version::{compare_versions, display_version};
use baas_updater::{
    RepositoryKind, UpdateChannel, WorkflowOptions,
    repo::{SourceProbe, SourceSelector, repository_urls},
};
use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64_STANDARD};
use rand::rngs::OsRng;
use rsa::{
    RsaPrivateKey,
    pkcs1v15::Pkcs1v15Sign,
    pkcs8::{DecodePrivateKey, EncodePrivateKey, LineEnding},
    traits::PublicKeyParts,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha1::Sha1;
use std::{
    fs,
    io::{ErrorKind, Read, Write},
    net::{TcpStream, ToSocketAddrs},
    path::{Path, PathBuf},
    process::Command,
    thread,
    time::{Duration, Instant},
};
use tauri::{AppHandle, Manager, State, ipc::Channel};
use tokio::{task::JoinSet, time};

const ANDROID_BACKEND_MESSAGE: &str = "Android embeds Python 3.9 through Chaquopy. Rust git2 tests repository mirrors and installs the backend into app-private storage; Python applies Android compatibility patches and starts the local service.";
const ANDROID_PACKAGE_NAME: &str = "io.github.kiramei.baas_tauri";
const ANDROID_STORAGE_ROOT_MARKER: &str = "baas-android-storage-root.txt";
const ANDROID_ADB_PRIVATE_KEY: &str = "adbkey";
const ANDROID_ADBD_CONNECT_TIMEOUT: Duration = Duration::from_secs(3);
const ANDROID_ADBD_AUTH_TIMEOUT: Duration = Duration::from_secs(90);
const ANDROID_ADBD_FAST_TIMEOUT: Duration = Duration::from_secs(4);
const SHA_TEST_TIMEOUT_SECONDS: f64 = 10.0;
const ANDROID_UPDATE_QUERY_TIMEOUT: Duration = Duration::from_secs(30);
static ANDROID_BACKEND_UPDATE_QUERY: UpdateQuery = UpdateQuery::new("Android backend update check");
static ANDROID_CLIENT_UPDATE_QUERY: UpdateQuery = UpdateQuery::new("Android client update check");
const TAURI_UPDATE_ENDPOINTS: &[&str] = &[
    "https://cnb.cool/kiramei/baas-tauri/-/releases/download/updater/update-cnb.json",
    "https://gh-proxy.org/https://github.com/Kiramei/baas-tauri/releases/download/updater/update-proxy.json",
    "https://github.com/Kiramei/baas-tauri/releases/download/updater/update.json",
];

#[derive(Clone, Copy)]
struct AndroidUpdateEndpointProbe;

impl SourceProbe for AndroidUpdateEndpointProbe {
    fn measure(&self, url: &str) -> baas_updater::UpdaterResult<Duration> {
        let started = Instant::now();
        fetch_android_update_metadata(url).map_err(baas_updater::UpdaterError::Network)?;
        Ok(started.elapsed())
    }
}

#[derive(Clone)]
struct TimedAndroidUpdateEndpointProbe {
    deadline: QueryDeadline,
    // Clone is deliberately tracked before SourceSelector spawns each detached probe thread.
    _lease: QueryProbeLease,
}

impl SourceProbe for TimedAndroidUpdateEndpointProbe {
    fn measure(&self, url: &str) -> baas_updater::UpdaterResult<Duration> {
        let started = Instant::now();
        fetch_android_update_metadata_before(url, self.deadline)
            .map_err(baas_updater::UpdaterError::Network)?;
        Ok(started.elapsed())
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StorageStartupState {
    pub store_path: PathBuf,
    pub storage_file_path: PathBuf,
    pub portable: bool,
}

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
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MirrorCValidateRequest {
    pub cdk: Option<String>,
    pub channel: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdaterWorkflowRequest {
    pub install_path: Option<PathBuf>,
    pub launch: Option<bool>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdaterVersionCheckRequest {
    pub channel: Option<String>,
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

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AndroidGamePackageRequest {
    pub package_name: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AndroidGameGestureRequest {
    pub package_name: String,
    pub x1: i32,
    pub y1: i32,
    pub x2: i32,
    pub y2: i32,
    pub duration_ms: u64,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AndroidScrcpyVirtualDisplayRequest {
    pub serial: Option<String>,
    pub config_id: Option<String>,
    pub package_name: Option<String>,
    pub activity_name: Option<String>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub density: Option<u32>,
    pub adb_path: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AndroidScrcpyVirtualDisplayReport {
    pub serial: String,
    pub display_id: u32,
    pub package_name: String,
    pub activity_name: String,
    pub display_id_file: PathBuf,
    pub mode: String,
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

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowAbortRequest {
    pub cleanup: Option<bool>,
    pub emit_events: Option<bool>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShortcutBindingRequest {
    pub id: String,
    pub config_id: String,
    pub accelerator: String,
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ShortcutRejectedBinding {
    pub id: String,
    pub config_id: String,
    pub accelerator: String,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ShortcutRegistrationReport {
    pub registered: Vec<Value>,
    pub rejected: Vec<ShortcutRejectedBinding>,
}

/// Performs the updater path exists non empty operation.
#[tauri::command]
pub fn updater_path_exists_non_empty(_path: PathBuf) -> bool {
    false
}

#[tauri::command]
pub async fn android_prepare_scrcpy_virtual_display(
    app: AppHandle,
    request: AndroidScrcpyVirtualDisplayRequest,
) -> Result<Value, String> {
    system_log(
        "INFO",
        "android_display",
        "Android virtual display preparation requested",
    );
    tauri::async_runtime::spawn_blocking(move || {
        android_prepare_scrcpy_virtual_display_blocking(app, request)
    })
    .await
    .map_err(|error| format!("Android virtual display preparation worker failed: {error}"))?
}

fn android_prepare_scrcpy_virtual_display_blocking(
    app: AppHandle,
    request: AndroidScrcpyVirtualDisplayRequest,
) -> Result<Value, String> {
    eprintln!("[BAAS_ANDROID_VD] prepare begin");
    let report = prepare_scrcpy_virtual_display_with_shizuku(&app, &request).map_err(|error| {
        eprintln!("[BAAS_ANDROID_VD] Shizuku display failed: {error}");
        format!("Shizuku background display failed: {error}")
    })?;
    eprintln!("[BAAS_ANDROID_VD] prepare success via Shizuku");
    Ok(json!(report))
}

#[tauri::command]
pub async fn android_cleanup_scrcpy_virtual_display(
    app: AppHandle,
    serial: Option<String>,
) -> Result<(), String> {
    system_log(
        "INFO",
        "android_display",
        "Android virtual display cleanup requested",
    );
    tauri::async_runtime::spawn_blocking(move || {
        android_cleanup_scrcpy_virtual_display_blocking(app, serial)
    })
    .await
    .map_err(|error| format!("Android virtual display cleanup worker failed: {error}"))?
}

#[tauri::command]
pub async fn android_scrcpy_virtual_display_status(
    app: AppHandle,
    serial: Option<String>,
) -> Result<Value, String> {
    system_log(
        "DEBUG",
        "android_display",
        "Android virtual display status requested",
    );
    tauri::async_runtime::spawn_blocking(move || {
        android_scrcpy_virtual_display_status_blocking(app, serial)
    })
    .await
    .map_err(|error| format!("Android virtual display status worker failed: {error}"))?
}

/// Returns the supported Blue Archive packages installed on this Android device.
#[tauri::command]
pub async fn android_list_games(app: AppHandle) -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let report = crate::backend_service::list_games(&app)?;
        serde_json::to_value(report).map_err(|error| error.to_string())
    })
    .await
    .map_err(|error| format!("Android installed-game query worker failed: {error}"))?
}

/// Transfers an embedded game task to the main display, or launches a game if no embedded session exists.
#[tauri::command]
pub async fn android_launch_game(
    app: AppHandle,
    request: AndroidGamePackageRequest,
) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        crate::backend_service::launch_game(&app, &request.package_name)?;
        // A foreground launch releases the owned display. Do not restore it from a stale marker.
        clear_android_display_marker(&app)
    })
    .await
    .map_err(|error| format!("Android game launch worker failed: {error}"))?
}

/// Captures the display which currently owns the selected game window.
#[tauri::command]
pub async fn android_game_screenshot(
    app: AppHandle,
    request: AndroidGamePackageRequest,
) -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let report = crate::backend_service::game_screenshot(&app, &request.package_name)?;
        serde_json::to_value(report).map_err(|error| error.to_string())
    })
    .await
    .map_err(|error| format!("Android game screenshot worker failed: {error}"))?
}

/// Captures a lightweight JPEG frame for the read-only Android live preview.
#[tauri::command]
pub async fn android_game_preview(
    app: AppHandle,
    request: AndroidGamePackageRequest,
) -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let report = crate::backend_service::game_preview(&app, &request.package_name)?;
        serde_json::to_value(report).map_err(|error| error.to_string())
    })
    .await
    .map_err(|error| format!("Android game preview worker failed: {error}"))?
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AndroidGameStreamRequest {
    fps: u32,
    bitrate: u32,
}

#[tauri::command]
pub async fn android_game_native_preview(app: AppHandle, request: Value) -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        crate::backend_service::game_native_preview(&app, request)
    })
    .await
    .map_err(|error| format!("Android native preview worker failed: {error}"))?
}

/// Keeps the owned game in-process while switching between embedded and manual fullscreen UI.
#[tauri::command]
pub async fn android_game_fullscreen(app: AppHandle, request: Value) -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        crate::backend_service::game_fullscreen(&app, request)
    })
    .await
    .map_err(|error| format!("Android fullscreen game worker failed: {error}"))?
}

/// Releases native manual-control isolation only after an explicit new script start.
#[tauri::command]
pub async fn android_game_resume_automation(
    app: AppHandle,
    request: Value,
) -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        crate::backend_service::game_resume_automation(&app, request)
    })
    .await
    .map_err(|error| format!("Android automation resume worker failed: {error}"))?
}

/// Establishes and returns the endpoint for the persistent binary H.264 stream.
#[tauri::command]
pub async fn android_game_stream_info(
    app: AppHandle,
    request: AndroidGameStreamRequest,
) -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let info = crate::backend_service::game_stream_info(
            &app,
            request.fps.clamp(1, 60),
            request.bitrate.clamp(256_000, 20_000_000),
        )?;
        serde_json::to_value(info).map_err(|error| error.to_string())
    })
    .await
    .map_err(|error| format!("Android game stream query worker failed: {error}"))?
}

/// Sends a touch or swipe to the selected game's Shizuku virtual display.
#[tauri::command]
pub async fn android_game_gesture(
    app: AppHandle,
    request: AndroidGameGestureRequest,
) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        crate::backend_service::game_gesture(
            &app,
            &request.package_name,
            (request.x1, request.y1),
            (request.x2, request.y2),
            request.duration_ms,
        )
    })
    .await
    .map_err(|error| format!("Android game gesture worker failed: {error}"))?
}

/// Reports whether Shizuku is installed, running, and authorized.
#[tauri::command]
pub async fn android_shizuku_status(app: AppHandle) -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let status = crate::backend_service::shizuku_status(&app)?;
        serde_json::to_value(status).map_err(|error| error.to_string())
    })
    .await
    .map_err(|error| format!("Android Shizuku status worker failed: {error}"))?
}

/// Opens Shizuku or requests its runtime authorization.
#[tauri::command]
pub async fn android_request_shizuku_permission(app: AppHandle) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        crate::backend_service::request_shizuku_permission(&app)
    })
    .await
    .map_err(|error| format!("Android Shizuku permission worker failed: {error}"))?
}

/// Opens only the installed Shizuku app after an explicit user action.
#[tauri::command]
pub async fn android_open_shizuku(app: AppHandle) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || crate::backend_service::open_shizuku(&app))
        .await
        .map_err(|error| format!("Android Shizuku launcher worker failed: {error}"))?
}

/// Applies the app palette to Android's status and navigation bars.
#[tauri::command]
pub async fn android_set_system_bars(
    app: AppHandle,
    background_color: String,
    dark_icons: bool,
) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        crate::backend_service::set_system_bars(&app, &background_color, dark_icons)
    })
    .await
    .map_err(|error| format!("Android system bar worker failed: {error}"))?
}

fn clear_android_display_marker(app: &AppHandle) -> Result<(), String> {
    let marker = android_storage_root(app)?
        .join("config")
        .join("scrcpy_display_id.txt");
    match fs::remove_file(marker) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!("Failed to clear native display state: {error}")),
    }
}

fn android_cleanup_scrcpy_virtual_display_blocking(
    app: AppHandle,
    serial: Option<String>,
) -> Result<(), String> {
    eprintln!("[BAAS_ANDROID_VD] cleanup begin");
    let mut log = Vec::new();
    let mut failures = Vec::new();
    let adb_serial = normalized_android_adb_serial(serial.as_deref());
    let auth_dir = android_storage_root(&app)
        .ok()
        .map(|root| root.join("config"));
    let force_stop_command = android_blue_archive_force_stop_shell_command();
    if crate::backend_service::shizuku_status(&app)
        .map(|status| status.shizuku_granted)
        .unwrap_or(false)
    {
        crate::backend_service::stop_shizuku_display(&app)?;
        // Native Shizuku capture does not own overlay_display_devices or an ADB
        // connection. Do not run legacy cleanup after a successful native stop.
        if crate::backend_service::shizuku_status(&app)?.shizuku_display_id >= 0 {
            return Err("The native game display is still active after stopping".to_string());
        }
        return clear_android_display_marker(&app);
    }
    match adb_direct_shell_with_timeout(
        &adb_serial,
        "settings delete global overlay_display_devices",
        &mut log,
        auth_dir.as_deref(),
        Duration::from_secs(12),
    ) {
        Ok(_) => {}
        Err(error) => failures.push(format!("embedded adbd delete overlay: {error}")),
    }
    let _ = adb_direct_shell_with_timeout(
        &adb_serial,
        &force_stop_command,
        &mut log,
        auth_dir.as_deref(),
        ANDROID_ADBD_FAST_TIMEOUT,
    );
    let _ = adb_direct_shell_with_timeout(
        &adb_serial,
        "pkill -f com.genymobile.scrcpy.Server",
        &mut log,
        auth_dir.as_deref(),
        ANDROID_ADBD_FAST_TIMEOUT,
    );
    let _ = run_android_shell_command("settings delete global overlay_display_devices", &mut log)
        .map_err(|error| failures.push(format!("app shell delete overlay: {error}")));
    let _ = run_android_shell_command(&force_stop_command, &mut log);
    let _ = run_android_shell_command("pkill -f com.genymobile.scrcpy.Server", &mut log);
    for adb_path in android_adb_candidates(None) {
        let adb_serial = normalized_android_adb_serial(serial.as_deref());
        let _ = run_command(&adb_path, &["connect", &adb_serial], &mut log);
        let _ = run_command(
            &adb_path,
            &[
                "-s",
                &adb_serial,
                "shell",
                "settings",
                "delete",
                "global",
                "overlay_display_devices",
            ],
            &mut log,
        )
        .map_err(|error| failures.push(format!("{adb_path} delete overlay: {error}")));
        let _ = run_command(
            &adb_path,
            &["-s", &adb_serial, "shell", &force_stop_command],
            &mut log,
        );
        let _ = run_command(
            &adb_path,
            &[
                "-s",
                &adb_serial,
                "shell",
                "pkill",
                "-f",
                "com.genymobile.scrcpy.Server",
            ],
            &mut log,
        );
    }

    if wait_android_overlay_setting_inactive_with_adbd(
        &adb_serial,
        auth_dir.as_deref(),
        &mut log,
        Duration::from_secs(3),
    ) || wait_android_overlay_setting_inactive(&mut log, Duration::from_millis(500))
    {
        if let Ok(root) = android_storage_root(&app) {
            let _ = fs::remove_file(root.join("config").join("scrcpy_display_id.txt"));
        }
        eprintln!("[BAAS_ANDROID_VD] cleanup completed");
        return Ok(());
    }

    Err(format!(
        "Android virtual display cleanup did not clear overlay_display_devices.\n{}",
        failures.join("\n")
    ))
}

fn android_scrcpy_virtual_display_status_blocking(
    app: AppHandle,
    serial: Option<String>,
) -> Result<Value, String> {
    let serial = normalized_android_adb_serial(serial.as_deref());
    let config_dir = android_storage_root(&app)?.join("config");
    let display_id_file = config_dir.join("scrcpy_display_id.txt");
    let mut log = Vec::new();
    let marker_display_id = fs::read_to_string(&display_id_file)
        .ok()
        .and_then(|value| value.trim().parse::<u32>().ok());
    let auth_dir = Some(config_dir.as_path());
    if let Ok(shizuku) = crate::backend_service::shizuku_status(&app) {
        if shizuku.shizuku_granted && shizuku.shizuku_display_id >= 0 {
            return Ok(json!(AndroidScrcpyVirtualDisplayStatus {
                active: true,
                serial: String::new(),
                display_id: Some(shizuku.shizuku_display_id as u32),
                display_id_file,
                setting: None,
                mode: "shizuku".to_string(),
                log,
            }));
        }
    }
    if crate::backend_service::shizuku_status(&app)
        .map(|status| status.shizuku_granted)
        .unwrap_or(false)
    {
        if let Ok(status) = android_virtual_display_status_from_shell(
            "shizuku",
            "",
            &display_id_file,
            marker_display_id,
            &mut log,
            |command, _| crate::backend_service::shizuku_shell(&app, command),
        ) {
            return Ok(json!(status));
        }
    }
    if let Ok(status) = android_virtual_display_status_from_shell(
        "embedded-adbd",
        &serial,
        &display_id_file,
        marker_display_id,
        &mut log,
        |command, log| {
            adb_direct_shell_with_timeout(
                &serial,
                command,
                log,
                auth_dir,
                ANDROID_ADBD_FAST_TIMEOUT,
            )
        },
    ) {
        return Ok(json!(status));
    }

    if let Ok(status) = android_virtual_display_status_from_shell(
        "app-shell",
        &serial,
        &display_id_file,
        marker_display_id,
        &mut log,
        run_android_shell_command,
    ) {
        return Ok(json!(status));
    }

    for adb_path in android_adb_candidates(None) {
        let adb_path_for_shell = adb_path.clone();
        if serial.contains(':') {
            let _ = run_command(&adb_path, &["connect", &serial], &mut log);
        }
        if let Ok(status) = android_virtual_display_status_from_shell(
            "local-adb",
            &serial,
            &display_id_file,
            marker_display_id,
            &mut log,
            |command, log| {
                run_command(&adb_path_for_shell, &["-s", &serial, "shell", command], log)
            },
        ) {
            return Ok(json!(status));
        }
    }

    Ok(json!(AndroidScrcpyVirtualDisplayStatus {
        active: marker_display_id.is_some(),
        serial,
        display_id: marker_display_id,
        display_id_file,
        setting: None,
        mode: "marker-only".to_string(),
        log,
    }))
}

/// Performs the updater get storage state operation.
#[tauri::command]
pub fn updater_get_storage_state(app: AppHandle) -> Result<StorageStartupState, String> {
    system_log(
        "DEBUG",
        "storage",
        "Android frontend storage state requested",
    );
    let storage_file_path = android_storage_root(&app)?.join(".app_storage.json");
    Ok(StorageStartupState {
        store_path: storage_file_path.clone(),
        storage_file_path,
        portable: false,
    })
}

fn prepare_scrcpy_virtual_display_with_shizuku(
    app: &AppHandle,
    request: &AndroidScrcpyVirtualDisplayRequest,
) -> Result<AndroidScrcpyVirtualDisplayReport, String> {
    let status = crate::backend_service::shizuku_status(app)?;
    if !status.shizuku_running {
        return Err("service is not running".to_string());
    }
    if !status.shizuku_granted {
        return Err("permission is not granted".to_string());
    }

    let width = request.width.unwrap_or(1280);
    let height = request.height.unwrap_or(720);
    let density = request.density.unwrap_or(240);
    let mut log = vec!["Shizuku privileged virtual-display service connected".to_string()];
    let package_name = match request.package_name.as_deref() {
        Some(package) if android_blue_archive_package_candidates().contains(&package) => {
            package.to_string()
        }
        Some(_) => return Err("unsupported Android game package".to_string()),
        None => resolve_android_blue_archive_package_with_shizuku(app)?,
    };
    let activity_name = match request.activity_name.as_deref().map(str::trim) {
        Some(activity) if !activity.is_empty() => activity.to_string(),
        _ => resolve_android_launcher_component_with_shizuku(app, &package_name)?,
    };
    let (display_id, local_device_port) =
        crate::backend_service::start_shizuku_display(app, width, height, density)?;
    if display_id <= 0 {
        return Err("Shizuku did not return a valid virtual display id".to_string());
    }
    let display_id = u32::try_from(display_id)
        .map_err(|_| "Shizuku returned an invalid virtual display id".to_string())?;
    crate::backend_service::launch_package_on_shizuku_display(
        app,
        &package_name,
        display_id as i32,
    )?;
    log.push(format!("launched {package_name} on display {display_id}"));

    finish_android_scrcpy_virtual_display(
        app,
        "shizuku",
        &format!("127.0.0.1:{local_device_port}"),
        request.config_id.as_deref(),
        AndroidDisplayLaunch {
            display_id,
            package_name,
            activity_name,
        },
        log,
    )
}

fn resolve_android_blue_archive_package_with_shizuku(app: &AppHandle) -> Result<String, String> {
    for package in android_blue_archive_package_candidates() {
        let output = crate::backend_service::shizuku_shell(
            app,
            &format!("pm path {package} 2>/dev/null || true"),
        )?;
        if output.lines().any(|line| line.starts_with("package:")) {
            return Ok((*package).to_string());
        }
    }
    Err("no supported Blue Archive package is installed".to_string())
}

fn resolve_android_launcher_component_with_shizuku(
    app: &AppHandle,
    package_name: &str,
) -> Result<String, String> {
    if !android_blue_archive_package_candidates().contains(&package_name) {
        return Err("unsupported Android game package".to_string());
    }
    let output = crate::backend_service::shizuku_shell(
        app,
        &format!(
            "cmd package resolve-activity --brief --user 0 -c android.intent.category.LAUNCHER {package_name}"
        ),
    )?;
    output
        .lines()
        .rev()
        .map(str::trim)
        .find(|line| line.starts_with(package_name) && line.contains('/'))
        .map(ToOwned::to_owned)
        .ok_or_else(|| format!("unable to resolve launcher activity for {package_name}"))
}

fn prepare_scrcpy_virtual_display_with_adbd(
    app: &AppHandle,
    request: &AndroidScrcpyVirtualDisplayRequest,
) -> Result<AndroidScrcpyVirtualDisplayReport, String> {
    let width = request.width.unwrap_or(1280);
    let height = request.height.unwrap_or(720);
    let density = request.density.unwrap_or(240);
    let serial = normalized_android_adb_serial(request.serial.as_deref());
    let auth_dir = android_storage_root(app)?.join("config");
    let mut log = Vec::new();

    adb_direct_shell(
        &serial,
        &format!("settings put global overlay_display_devices {width}x{height}/{density}"),
        &mut log,
        Some(&auth_dir),
    )?;
    thread::sleep(Duration::from_secs(2));
    let display_dump = adb_direct_shell(
        &serial,
        "dumpsys window displays",
        &mut log,
        Some(&auth_dir),
    )?;
    let display_id =
        parse_android_overlay_display_id(&display_dump, width, height).ok_or_else(|| {
            format!("failed to find overlay display in dumpsys output:\n{display_dump}")
        })?;
    let package_name = resolve_requested_android_package_with_adbd(
        request.package_name.as_deref(),
        &serial,
        &mut log,
        &auth_dir,
    )?;
    let activity_name = match request.activity_name.clone() {
        Some(activity) if !activity.trim().is_empty() => activity,
        _ => resolve_android_launcher_activity_with_adbd(
            &serial,
            &package_name,
            &mut log,
            &auth_dir,
        )?,
    };

    start_android_activity_on_display_with_adbd(
        &serial,
        display_id,
        &package_name,
        &activity_name,
        &mut log,
        &auth_dir,
    )?;

    finish_android_scrcpy_virtual_display(
        app,
        "embedded-adbd",
        &serial,
        request.config_id.as_deref(),
        AndroidDisplayLaunch {
            display_id,
            package_name,
            activity_name,
        },
        log,
    )
}

fn start_android_activity_on_display_with_adbd(
    serial: &str,
    display_id: u32,
    package_name: &str,
    activity_name: &str,
    log: &mut Vec<String>,
    auth_dir: &Path,
) -> Result<(), String> {
    let component = format!("{package_name}/{activity_name}");
    let command = format!("am start-activity --display {display_id} -n {component}");
    let mut last_start_output = String::new();
    let mut last_display_dump = String::new();

    adb_direct_shell(
        serial,
        &format!("am force-stop --user 0 {package_name}"),
        log,
        Some(auth_dir),
    )?;
    thread::sleep(Duration::from_millis(300));

    for attempt in 1..=6 {
        log.push(format!(
            "starting {component} on Android display {display_id}, attempt {attempt}/6"
        ));
        last_start_output = adb_direct_shell(serial, &command, log, Some(auth_dir))?;
        thread::sleep(Duration::from_secs(2));
        last_display_dump =
            adb_direct_shell(serial, "dumpsys window displays", log, Some(auth_dir))?;
        if android_display_contains_activity(
            &last_display_dump,
            display_id,
            package_name,
            activity_name,
        ) {
            log.push(format!(
                "verified {component} is running on Android display {display_id}"
            ));
            return Ok(());
        }

        // Some game SDK splash activities create the Unity task on display 0
        // even when the launcher was started with --display. Move the whole
        // root task so subsequent activities and automation stay headless.
        let stack_dump = adb_direct_shell(serial, "cmd activity stack list", log, Some(auth_dir))?;
        if let Some(root_task_id) = android_root_task_for_package(&stack_dump, package_name) {
            adb_direct_shell(
                serial,
                &format!("cmd activity display move-stack {root_task_id} {display_id}"),
                log,
                Some(auth_dir),
            )?;
            thread::sleep(Duration::from_secs(1));
            last_display_dump =
                adb_direct_shell(serial, "dumpsys window displays", log, Some(auth_dir))?;
            if android_display_contains_activity(
                &last_display_dump,
                display_id,
                package_name,
                activity_name,
            ) {
                log.push(format!(
                    "moved {package_name} root task {root_task_id} to Android display {display_id}"
                ));
                return Ok(());
            }
        }
    }

    Err(format!(
        "{component} did not become visible on Android display {display_id} after retries.\nLast start output:\n{last_start_output}\nLast display dump:\n{last_display_dump}"
    ))
}

fn android_root_task_for_package(stack_dump: &str, package_name: &str) -> Option<u32> {
    let mut root_task_id = None;
    for line in stack_dump.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("RootTask id=") {
            root_task_id = rest
                .split_whitespace()
                .next()
                .and_then(|value| value.parse::<u32>().ok());
            continue;
        }
        if root_task_id.is_some() && trimmed.contains(package_name) {
            return root_task_id;
        }
    }
    None
}

fn android_display_contains_activity(
    display_dump: &str,
    display_id: u32,
    package_name: &str,
    _activity_name: &str,
) -> bool {
    let display_marker = format!("Display: mDisplayId={display_id}");
    let mut in_target_display = false;

    for line in display_dump.lines() {
        if line.contains("Display: mDisplayId=") {
            in_target_display = line.contains(&display_marker);
            continue;
        }
        // Game launchers commonly replace their splash Activity immediately.
        // The package on the requested display is the stable invariant.
        if in_target_display && line.contains(package_name) {
            return true;
        }
    }
    false
}

fn prepare_scrcpy_virtual_display_with_shell(
    app: &AppHandle,
    request: &AndroidScrcpyVirtualDisplayRequest,
) -> Result<AndroidScrcpyVirtualDisplayReport, String> {
    let width = request.width.unwrap_or(1280);
    let height = request.height.unwrap_or(720);
    let density = request.density.unwrap_or(240);
    let mut log = Vec::new();

    run_command(
        "settings",
        &[
            "put",
            "global",
            "overlay_display_devices",
            &format!("{width}x{height}/{density}"),
        ],
        &mut log,
    )?;
    thread::sleep(Duration::from_secs(2));
    let display_dump = run_command("dumpsys", &["window", "displays"], &mut log)?;
    let display_id =
        parse_android_overlay_display_id(&display_dump, width, height).ok_or_else(|| {
            format!("failed to find overlay display in dumpsys output:\n{display_dump}")
        })?;
    let package_name = match request.package_name.clone() {
        Some(package) if !package.trim().is_empty() => package,
        _ => resolve_android_blue_archive_package_with_shell(&mut log)?,
    };
    let activity_name = match request.activity_name.clone() {
        Some(activity) if !activity.trim().is_empty() => activity,
        _ => resolve_android_launcher_activity_with_shell(&package_name, &mut log)?,
    };

    run_command(
        "am",
        &[
            "start-activity",
            "--display",
            &display_id.to_string(),
            "-n",
            &format!("{package_name}/{activity_name}"),
        ],
        &mut log,
    )?;

    finish_android_scrcpy_virtual_display(
        app,
        "app-shell",
        "",
        request.config_id.as_deref(),
        AndroidDisplayLaunch {
            display_id,
            package_name,
            activity_name,
        },
        log,
    )
}

fn prepare_scrcpy_virtual_display_with_adb(
    app: &AppHandle,
    request: &AndroidScrcpyVirtualDisplayRequest,
) -> Result<AndroidScrcpyVirtualDisplayReport, String> {
    let width = request.width.unwrap_or(1280);
    let height = request.height.unwrap_or(720);
    let density = request.density.unwrap_or(240);
    let serial = normalized_android_adb_serial(request.serial.as_deref());
    let mut errors = Vec::new();

    for adb_path in android_adb_candidates(request.adb_path.as_deref()) {
        let mut log = Vec::new();
        if serial.contains(':') {
            let _ = run_command(&adb_path, &["connect", &serial], &mut log);
        }
        let result = (|| {
            run_command(
                &adb_path,
                &[
                    "-s",
                    &serial,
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
            let display_dump = run_command(
                &adb_path,
                &["-s", &serial, "shell", "dumpsys", "window", "displays"],
                &mut log,
            )?;
            let display_id = parse_android_overlay_display_id(&display_dump, width, height)
                .ok_or_else(|| {
                    format!("failed to find overlay display in dumpsys output:\n{display_dump}")
                })?;
            let package_name = match request.package_name.clone() {
                Some(package) if !package.trim().is_empty() => package,
                _ => resolve_android_blue_archive_package_with_adb(&adb_path, &serial, &mut log)?,
            };
            let activity_name = match request.activity_name.clone() {
                Some(activity) if !activity.trim().is_empty() => activity,
                _ => resolve_android_launcher_activity_with_adb(
                    &adb_path,
                    &serial,
                    &package_name,
                    &mut log,
                )?,
            };
            run_command(
                &adb_path,
                &[
                    "-s",
                    &serial,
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
            finish_android_scrcpy_virtual_display(
                app,
                "local-adb",
                &serial,
                request.config_id.as_deref(),
                AndroidDisplayLaunch {
                    display_id,
                    package_name,
                    activity_name: activity_name.clone(),
                },
                log,
            )
        })();

        match result {
            Ok(report) => return Ok(report),
            Err(error) => errors.push(format!("{adb_path}: {error}")),
        }
    }

    Err(errors.join("\n"))
}

fn parse_android_launcher_activity(package_name: &str, output: &str) -> Result<String, String> {
    output
        .lines()
        .rev()
        .map(str::trim)
        .find_map(|line| {
            line.strip_prefix(&format!("{package_name}/"))
                .map(str::to_string)
        })
        .filter(|activity| !activity.is_empty())
        .ok_or_else(|| format!("unable to resolve launcher activity for {package_name}: {output}"))
}

fn resolve_android_launcher_activity_with_adbd(
    serial: &str,
    package_name: &str,
    log: &mut Vec<String>,
    auth_dir: &Path,
) -> Result<String, String> {
    let output = adb_direct_shell(
        serial,
        &format!(
            "cmd package resolve-activity --brief --user 0 -c android.intent.category.LAUNCHER {package_name}"
        ),
        log,
        Some(auth_dir),
    )?;
    parse_android_launcher_activity(package_name, &output)
}

fn resolve_android_launcher_activity_with_shell(
    package_name: &str,
    log: &mut Vec<String>,
) -> Result<String, String> {
    let output = run_command(
        "cmd",
        &[
            "package",
            "resolve-activity",
            "--brief",
            "--user",
            "0",
            "-c",
            "android.intent.category.LAUNCHER",
            package_name,
        ],
        log,
    )?;
    parse_android_launcher_activity(package_name, &output)
}

fn resolve_android_launcher_activity_with_adb(
    adb_path: &str,
    serial: &str,
    package_name: &str,
    log: &mut Vec<String>,
) -> Result<String, String> {
    let output = run_command(
        adb_path,
        &[
            "-s",
            serial,
            "shell",
            "cmd",
            "package",
            "resolve-activity",
            "--brief",
            "--user",
            "0",
            "-c",
            "android.intent.category.LAUNCHER",
            package_name,
        ],
        log,
    )?;
    parse_android_launcher_activity(package_name, &output)
}

struct AndroidDisplayLaunch {
    display_id: u32,
    package_name: String,
    activity_name: String,
}

fn finish_android_scrcpy_virtual_display(
    app: &AppHandle,
    mode: &str,
    serial: &str,
    config_id: Option<&str>,
    launch: AndroidDisplayLaunch,
    log: Vec<String>,
) -> Result<AndroidScrcpyVirtualDisplayReport, String> {
    let AndroidDisplayLaunch {
        display_id,
        package_name,
        activity_name,
    } = launch;
    let config_dir = android_storage_root(app)?.join("config");
    fs::create_dir_all(&config_dir).map_err(|error| error.to_string())?;
    let display_id_file = config_dir.join("scrcpy_display_id.txt");
    fs::write(&display_id_file, display_id.to_string()).map_err(|error| error.to_string())?;
    let native_capture = mode == "shizuku";
    // The installed backend owns display adapters and game recognition.
    patch_android_scrcpy_profile_config(app, config_id, serial, native_capture)?;
    Ok(AndroidScrcpyVirtualDisplayReport {
        serial: serial.to_string(),
        display_id,
        package_name,
        activity_name,
        display_id_file,
        mode: mode.to_string(),
        log,
    })
}

fn patch_android_scrcpy_profile_config(
    app: &AppHandle,
    config_id: Option<&str>,
    serial: &str,
    native_capture: bool,
) -> Result<(), String> {
    let Some(config_id) = config_id.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(());
    };
    if config_id.contains('/') || config_id.contains('\\') || config_id.contains("..") {
        return Err(format!(
            "invalid config id for Android scrcpy patch: {config_id}"
        ));
    }
    let config_path = android_storage_root(app)?
        .join("config")
        .join(config_id)
        .join("config.json");
    if !config_path.exists() {
        return Ok(());
    }
    let raw = fs::read_to_string(&config_path).map_err(|error| error.to_string())?;
    let mut value: Value = serde_json::from_str(&raw).map_err(|error| error.to_string())?;
    let object = value
        .as_object_mut()
        .ok_or_else(|| format!("config is not a JSON object: {}", config_path.display()))?;
    let (adb_ip, adb_port) = serial
        .rsplit_once(':')
        .map(|(host, port)| (host.to_string(), port.to_string()))
        .unwrap_or_else(|| ("127.0.0.1".to_string(), "5555".to_string()));
    let method = if native_capture {
        "android_local"
    } else {
        "adb"
    };
    object.insert("screenshot_method".to_string(), json!(method));
    object.insert("control_method".to_string(), json!(method));
    object.insert("adbIP".to_string(), json!(adb_ip));
    object.insert("adbPort".to_string(), json!(adb_port));
    let pretty = serde_json::to_string_pretty(&value).map_err(|error| error.to_string())?;
    fs::write(&config_path, format!("{pretty}\n")).map_err(|error| error.to_string())?;
    Ok(())
}

fn run_command(program: &str, args: &[&str], log: &mut Vec<String>) -> Result<String, String> {
    let output = Command::new(program)
        .args(args)
        .output()
        .map_err(|error| format!("{program} not executable: {error}"))?;
    let stdout = String::from_utf8_lossy(&output.stdout).to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).to_string();
    log.push(format!("{program} {}", args.join(" ")));
    if !stdout.trim().is_empty() {
        log.push(stdout.trim().to_string());
    }
    if !stderr.trim().is_empty() {
        log.push(stderr.trim().to_string());
    }
    if !output.status.success() {
        return Err(format!(
            "{program} {} failed\n{}{}",
            args.join(" "),
            stdout,
            stderr
        ));
    }
    Ok(stdout)
}

fn run_android_shell_command(command: &str, log: &mut Vec<String>) -> Result<String, String> {
    if command.trim().is_empty() {
        return Err("empty Android shell command".to_string());
    }
    run_command("sh", &["-c", command], log)
}

fn android_blue_archive_force_stop_shell_command() -> String {
    android_blue_archive_package_candidates()
        .iter()
        .map(|package| format!("am force-stop {package} >/dev/null 2>&1 || true"))
        .collect::<Vec<_>>()
        .join("; ")
}

fn android_overlay_setting_is_inactive(log: &mut Vec<String>) -> bool {
    match run_command(
        "settings",
        &["get", "global", "overlay_display_devices"],
        log,
    ) {
        Ok(value) => {
            let trimmed = value.trim();
            trimmed.is_empty() || trimmed == "null" || trimmed.eq_ignore_ascii_case("deleted")
        }
        Err(_) => false,
    }
}

fn wait_android_overlay_setting_inactive(log: &mut Vec<String>, timeout: Duration) -> bool {
    let deadline = Instant::now() + timeout;
    loop {
        if android_overlay_setting_is_inactive(log) {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        thread::sleep(Duration::from_millis(250));
    }
}

fn android_overlay_setting_is_inactive_with_adbd(
    serial: &str,
    auth_dir: Option<&Path>,
    log: &mut Vec<String>,
) -> bool {
    match adb_direct_shell_with_timeout(
        serial,
        "settings get global overlay_display_devices",
        log,
        auth_dir,
        ANDROID_ADBD_FAST_TIMEOUT,
    ) {
        Ok(value) => {
            let trimmed = value.trim();
            trimmed.is_empty() || trimmed == "null" || trimmed.eq_ignore_ascii_case("deleted")
        }
        Err(_) => false,
    }
}

fn wait_android_overlay_setting_inactive_with_adbd(
    serial: &str,
    auth_dir: Option<&Path>,
    log: &mut Vec<String>,
    timeout: Duration,
) -> bool {
    let deadline = Instant::now() + timeout;
    loop {
        if android_overlay_setting_is_inactive_with_adbd(serial, auth_dir, log) {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        thread::sleep(Duration::from_millis(250));
    }
}

fn android_virtual_display_status_from_shell<F>(
    mode: &str,
    serial: &str,
    display_id_file: &Path,
    marker_display_id: Option<u32>,
    log: &mut Vec<String>,
    mut shell: F,
) -> Result<AndroidScrcpyVirtualDisplayStatus, String>
where
    F: FnMut(&str, &mut Vec<String>) -> Result<String, String>,
{
    let setting = shell("settings get global overlay_display_devices", log)
        .map(|value| value.trim().to_string())?;
    let active_setting =
        !setting.is_empty() && setting != "null" && !setting.eq_ignore_ascii_case("deleted");
    let display_dump = shell("dumpsys window displays", log).unwrap_or_default();
    let display_id = parse_android_overlay_display_id(&display_dump, 1280, 720)
        .or_else(|| parse_android_overlay_display_id_from_display_dump(&display_dump))
        .or(marker_display_id);

    if !active_setting {
        let _ = fs::remove_file(display_id_file);
    }

    Ok(AndroidScrcpyVirtualDisplayStatus {
        active: active_setting,
        serial: serial.to_string(),
        display_id: if active_setting { display_id } else { None },
        display_id_file: display_id_file.to_path_buf(),
        setting: if setting.is_empty() {
            None
        } else {
            Some(setting)
        },
        mode: mode.to_string(),
        log: log.clone(),
    })
}

fn parse_android_overlay_display_id(dump: &str, width: u32, height: u32) -> Option<u32> {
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

fn parse_android_overlay_display_id_from_display_dump(dump: &str) -> Option<u32> {
    let mut candidates = Vec::new();
    for line in dump.lines() {
        let trimmed = line.trim();
        if !(trimmed.contains("Display: mDisplayId=") && trimmed.contains("overlay")) {
            continue;
        }
        let Some(rest) = trimmed.split("Display: mDisplayId=").nth(1) else {
            continue;
        };
        let digits: String = rest.chars().take_while(|ch| ch.is_ascii_digit()).collect();
        if let Ok(display_id) = digits.parse::<u32>() {
            if display_id != 0 {
                candidates.push(display_id);
            }
        }
    }
    candidates.into_iter().max()
}

fn android_blue_archive_package_candidates() -> &'static [&'static str] {
    &[
        "com.RoamingStar.BlueArchive.bilibili",
        "com.RoamingStar.BlueArchive",
        "com.YostarJP.BlueArchive",
        "com.nexon.bluearchive",
        "com.nexon.bluearchiveteen",
        "com.nexon.bluearchiveone",
    ]
}

fn resolve_android_blue_archive_package_with_shell(
    log: &mut Vec<String>,
) -> Result<String, String> {
    for package in android_blue_archive_package_candidates() {
        if run_command("pm", &["path", package], log)
            .map(|output| output.contains("package:"))
            .unwrap_or(false)
        {
            return Ok(package.to_string());
        }
    }
    Err("Blue Archive package not found".to_string())
}

fn resolve_android_blue_archive_package_with_adb(
    adb_path: &str,
    serial: &str,
    log: &mut Vec<String>,
) -> Result<String, String> {
    for package in android_blue_archive_package_candidates() {
        if run_command(
            adb_path,
            &["-s", serial, "shell", "pm", "path", package],
            log,
        )
        .map(|output| output.contains("package:"))
        .unwrap_or(false)
        {
            return Ok(package.to_string());
        }
    }
    Err("Blue Archive package not found".to_string())
}

fn resolve_android_blue_archive_package_with_adbd(
    serial: &str,
    log: &mut Vec<String>,
    auth_dir: &Path,
) -> Result<String, String> {
    for package in android_blue_archive_package_candidates() {
        if adb_direct_shell(serial, &format!("pm path {package}"), log, Some(auth_dir))
            .map(|output| output.contains("package:"))
            .unwrap_or(false)
        {
            return Ok(package.to_string());
        }
    }
    Err("Blue Archive package not found".to_string())
}

fn resolve_requested_android_package_with_adbd(
    preferred: Option<&str>,
    serial: &str,
    log: &mut Vec<String>,
    auth_dir: &Path,
) -> Result<String, String> {
    if let Some(package) = preferred.map(str::trim).filter(|value| !value.is_empty()) {
        let installed =
            adb_direct_shell(serial, &format!("pm path {package}"), log, Some(auth_dir))
                .map(|output| output.contains("package:"))
                .unwrap_or(false);
        if installed {
            return Ok(package.to_string());
        }
        log.push(format!(
            "configured Android package {package} is unavailable; resolving an installed Blue Archive variant"
        ));
    }
    resolve_android_blue_archive_package_with_adbd(serial, log, auth_dir)
}

fn normalized_android_adb_serial(serial: Option<&str>) -> String {
    let serial = serial.unwrap_or("").trim();
    if serial.is_empty() || serial == "auto" || serial.starts_with("emulator-") {
        return "127.0.0.1:5555".to_string();
    }
    serial.to_string()
}

fn android_adb_candidates(configured: Option<&str>) -> Vec<String> {
    let mut candidates = Vec::new();
    if let Some(path) = configured.map(str::trim).filter(|path| !path.is_empty()) {
        candidates.push(path.to_string());
    }
    candidates.push("/data/local/tmp/adb".to_string());
    candidates.push("adb".to_string());
    candidates
}

#[derive(Debug)]
struct AdbPacket {
    command: [u8; 4],
    arg0: u32,
    payload: Vec<u8>,
}

fn adb_direct_shell(
    serial: &str,
    command: &str,
    log: &mut Vec<String>,
    auth_dir: Option<&Path>,
) -> Result<String, String> {
    adb_direct_shell_with_timeout(serial, command, log, auth_dir, ANDROID_ADBD_AUTH_TIMEOUT)
}

fn adb_direct_shell_with_timeout(
    serial: &str,
    command: &str,
    log: &mut Vec<String>,
    auth_dir: Option<&Path>,
    io_timeout: Duration,
) -> Result<String, String> {
    adb_direct_shell_service_with_timeout(serial, command, log, auth_dir, io_timeout, false)
}

fn adb_direct_shell_v2_with_timeout(
    serial: &str,
    command: &str,
    log: &mut Vec<String>,
    auth_dir: Option<&Path>,
    io_timeout: Duration,
) -> Result<String, String> {
    adb_direct_shell_service_with_timeout(serial, command, log, auth_dir, io_timeout, true)
}

fn adb_direct_shell_service_with_timeout(
    serial: &str,
    command: &str,
    log: &mut Vec<String>,
    auth_dir: Option<&Path>,
    io_timeout: Duration,
    shell_v2: bool,
) -> Result<String, String> {
    log.push(format!("embedded-adbd -s {serial} shell {command}"));
    let mut stream = adb_connect_with_timeout(serial, io_timeout)?;
    adb_write_packet(&mut stream, *b"CNXN", 0x0100_0000, 256 * 1024, b"host::\0")?;
    let mut auth_attempted = false;
    loop {
        let packet = adb_read_packet(&mut stream)?;
        match &packet.command {
            b"CNXN" => break,
            b"AUTH" => {
                let auth_dir = auth_dir.ok_or_else(|| {
                    "adbd requires AUTH but no Android adb auth key directory is available"
                        .to_string()
                })?;
                let auth_key = load_or_create_adb_auth_key(auth_dir)?;
                match packet.arg0 {
                    1 if !auth_attempted => {
                        log.push(
                            "embedded adbd requested AUTH; sending BAAS Android adb key signature"
                                .to_string(),
                        );
                        eprintln!(
                            "[BAAS_ANDROID_VD] embedded adbd requested AUTH; sending signature"
                        );
                        let signature = sign_adb_auth_token(&auth_key, &packet.payload)?;
                        adb_write_packet(&mut stream, *b"AUTH", 2, 0, &signature)?;
                        auth_attempted = true;
                    }
                    1 => {
                        log.push(
                            "embedded adbd still requires AUTH; sending public key baas-tauri@android. Approve the USB debugging dialog on the phone if it appears."
                                .to_string(),
                        );
                        eprintln!(
                            "[BAAS_ANDROID_VD] waiting for Android adb authorization for baas-tauri@android"
                        );
                        let public_key = encode_adb_public_key(&auth_key)?;
                        adb_write_packet(&mut stream, *b"AUTH", 3, 0, public_key.as_bytes())?;
                    }
                    other => {
                        return Err(format!("unsupported adbd AUTH type: {other}"));
                    }
                }
            }
            other => {
                return Err(format!(
                    "unexpected packet during CNXN: {}",
                    String::from_utf8_lossy(other)
                ));
            }
        }
    }

    let local_id = 1;
    let service_name = if shell_v2 {
        format!("shell,v2,raw:{command}")
    } else {
        format!("shell:{command}")
    };
    let mut service = service_name.into_bytes();
    service.push(0);
    adb_write_packet(&mut stream, *b"OPEN", local_id, 0, &service)?;

    let mut remote_id = 0;
    let mut output = Vec::new();
    loop {
        let packet = adb_read_packet(&mut stream)?;
        match &packet.command {
            b"OKAY" => {
                remote_id = packet.arg0;
            }
            b"WRTE" => {
                if remote_id == 0 {
                    remote_id = packet.arg0;
                }
                output.extend_from_slice(&packet.payload);
                adb_write_packet(&mut stream, *b"OKAY", local_id, remote_id, b"")?;
            }
            b"CLSE" => {
                let _ = adb_write_packet(&mut stream, *b"CLSE", local_id, remote_id, b"");
                break;
            }
            b"FAIL" => {
                return Err(String::from_utf8_lossy(&packet.payload).to_string());
            }
            other => {
                return Err(format!(
                    "unexpected packet during shell: {}",
                    String::from_utf8_lossy(other)
                ));
            }
        }
    }
    let text = if shell_v2 {
        decode_adb_shell_v2(&output)?
    } else {
        String::from_utf8_lossy(&output).trim_end().to_string()
    };
    if !text.trim().is_empty() {
        log.push(text.clone());
    }
    Ok(text)
}

fn decode_adb_shell_v2(output: &[u8]) -> Result<String, String> {
    let mut cursor = 0usize;
    let mut text = Vec::new();
    while cursor < output.len() {
        if output.len() - cursor < 5 {
            return Err("truncated adb shell v2 frame".to_string());
        }
        let stream_id = output[cursor];
        let length = u32::from_le_bytes([
            output[cursor + 1],
            output[cursor + 2],
            output[cursor + 3],
            output[cursor + 4],
        ]) as usize;
        cursor += 5;
        if output.len() - cursor < length {
            return Err("truncated adb shell v2 payload".to_string());
        }
        if stream_id == 1 || stream_id == 2 {
            text.extend_from_slice(&output[cursor..cursor + length]);
        }
        cursor += length;
    }
    Ok(String::from_utf8_lossy(&text).trim_end().to_string())
}

fn load_or_create_adb_auth_key(auth_dir: &Path) -> Result<RsaPrivateKey, String> {
    fs::create_dir_all(auth_dir).map_err(|error| {
        format!(
            "failed to create adb auth dir {}: {error}",
            auth_dir.display()
        )
    })?;
    let key_path = auth_dir.join(ANDROID_ADB_PRIVATE_KEY);
    if key_path.exists() {
        let pem = fs::read_to_string(&key_path).map_err(|error| {
            format!(
                "failed to read adb auth key {}: {error}",
                key_path.display()
            )
        })?;
        return RsaPrivateKey::from_pkcs8_pem(&pem).map_err(|error| {
            format!(
                "failed to parse adb auth key {}: {error}",
                key_path.display()
            )
        });
    }

    let mut rng = OsRng;
    let key = RsaPrivateKey::new(&mut rng, 2048)
        .map_err(|error| format!("failed to generate adb auth key: {error}"))?;
    let pem = key
        .to_pkcs8_pem(LineEnding::LF)
        .map_err(|error| format!("failed to encode adb auth key: {error}"))?;
    fs::write(&key_path, pem.as_bytes()).map_err(|error| {
        format!(
            "failed to write adb auth key {}: {error}",
            key_path.display()
        )
    })?;
    Ok(key)
}

fn sign_adb_auth_token(key: &RsaPrivateKey, token: &[u8]) -> Result<Vec<u8>, String> {
    if token.len() != 20 {
        return Err(format!(
            "unexpected adbd AUTH token length: {}",
            token.len()
        ));
    }
    key.sign(Pkcs1v15Sign::new::<Sha1>(), token)
        .map_err(|error| format!("failed to sign adbd AUTH token: {error}"))
}

fn encode_adb_public_key(key: &RsaPrivateKey) -> Result<String, String> {
    const ADB_RSA_BITS: usize = 2048;
    const ADB_RSA_BYTES: usize = ADB_RSA_BITS / 8;
    const ADB_RSA_WORDS: u32 = (ADB_RSA_BYTES / 4) as u32;

    let n = key.n();
    if n.bits() > ADB_RSA_BITS {
        return Err(format!(
            "adb auth key modulus is too large: {} bits",
            n.bits()
        ));
    }

    let mut modulus = n.to_bytes_le();
    modulus.resize(ADB_RSA_BYTES, 0);
    let n0 = u32::from_le_bytes([modulus[0], modulus[1], modulus[2], modulus[3]]);
    let n0inv = 0u32.wrapping_sub(mod_inverse_u32(n0)?);

    let r = rsa::BigUint::from(1u8) << ADB_RSA_BITS;
    let rr = (&r * &r) % n;
    let mut rr_bytes = rr.to_bytes_le();
    rr_bytes.resize(ADB_RSA_BYTES, 0);

    let exponent_bytes = key.e().to_bytes_le();
    let exponent = match exponent_bytes.as_slice() {
        [] => 0,
        [a] => u32::from(*a),
        [a, b] => u32::from_le_bytes([*a, *b, 0, 0]),
        [a, b, c] => u32::from_le_bytes([*a, *b, *c, 0]),
        [a, b, c, d, ..] => u32::from_le_bytes([*a, *b, *c, *d]),
    };

    let mut blob = Vec::with_capacity(4 + 4 + ADB_RSA_BYTES + ADB_RSA_BYTES + 4);
    blob.extend_from_slice(&ADB_RSA_WORDS.to_le_bytes());
    blob.extend_from_slice(&n0inv.to_le_bytes());
    blob.extend_from_slice(&modulus);
    blob.extend_from_slice(&rr_bytes);
    blob.extend_from_slice(&exponent.to_le_bytes());

    Ok(format!(
        "{} baas-tauri@android\0",
        BASE64_STANDARD.encode(blob)
    ))
}

fn mod_inverse_u32(value: u32) -> Result<u32, String> {
    if value.is_multiple_of(2) {
        return Err("adb auth modulus low word is not odd".to_string());
    }
    let modulus = 1i64 << 32;
    let mut t = 0i64;
    let mut new_t = 1i64;
    let mut r = modulus;
    let mut new_r = i64::from(value);

    while new_r != 0 {
        let quotient = r / new_r;
        (t, new_t) = (new_t, t - quotient * new_t);
        (r, new_r) = (new_r, r - quotient * new_r);
    }

    if r > 1 {
        return Err("adb auth modulus low word is not invertible".to_string());
    }
    if t < 0 {
        t += modulus;
    }
    Ok(t as u32)
}

fn adb_connect_with_timeout(serial: &str, io_timeout: Duration) -> Result<TcpStream, String> {
    let (host, port) = parse_adbd_serial(serial)?;
    let mut addrs = (host.as_str(), port)
        .to_socket_addrs()
        .map_err(|error| format!("invalid adbd address {serial}: {error}"))?;
    let addr = addrs
        .next()
        .ok_or_else(|| format!("invalid adbd address {serial}: no socket address"))?;
    let stream = TcpStream::connect_timeout(&addr, ANDROID_ADBD_CONNECT_TIMEOUT)
        .map_err(|error| format!("failed to connect adbd at {host}:{port}: {error}"))?;
    stream
        .set_read_timeout(Some(io_timeout))
        .map_err(|error| error.to_string())?;
    stream
        .set_write_timeout(Some(io_timeout))
        .map_err(|error| error.to_string())?;
    Ok(stream)
}

fn parse_adbd_serial(serial: &str) -> Result<(String, u16), String> {
    let serial = serial.trim();
    let (host, port) = serial
        .rsplit_once(':')
        .ok_or_else(|| format!("embedded adbd serial must be host:port, got {serial}"))?;
    let port = port
        .parse::<u16>()
        .map_err(|error| format!("invalid adbd port in {serial}: {error}"))?;
    if host.trim().is_empty() {
        return Err(format!("invalid adbd host in {serial}"));
    }
    Ok((host.to_string(), port))
}

fn adb_command_to_u32(command: [u8; 4]) -> u32 {
    u32::from_le_bytes(command)
}

fn adb_write_packet(
    stream: &mut TcpStream,
    command: [u8; 4],
    arg0: u32,
    arg1: u32,
    payload: &[u8],
) -> Result<(), String> {
    let command_u32 = adb_command_to_u32(command);
    let checksum = payload
        .iter()
        .fold(0u32, |sum, byte| sum.wrapping_add(*byte as u32));
    let mut header = Vec::with_capacity(24);
    for value in [
        command_u32,
        arg0,
        arg1,
        payload.len() as u32,
        checksum,
        command_u32 ^ 0xffff_ffff,
    ] {
        header.extend_from_slice(&value.to_le_bytes());
    }
    stream
        .write_all(&header)
        .map_err(|error| error.to_string())?;
    stream
        .write_all(payload)
        .map_err(|error| error.to_string())?;
    Ok(())
}

fn adb_read_packet(stream: &mut TcpStream) -> Result<AdbPacket, String> {
    let mut header = [0u8; 24];
    stream
        .read_exact(&mut header)
        .map_err(|error| format_adb_read_error("header", error))?;
    let command = [header[0], header[1], header[2], header[3]];
    let command_u32 = u32::from_le_bytes(command);
    let arg0 = u32::from_le_bytes([header[4], header[5], header[6], header[7]]);
    let payload_len = u32::from_le_bytes([header[12], header[13], header[14], header[15]]) as usize;
    let checksum = u32::from_le_bytes([header[16], header[17], header[18], header[19]]);
    let magic = u32::from_le_bytes([header[20], header[21], header[22], header[23]]);
    if magic != (command_u32 ^ 0xffff_ffff) {
        return Err(format!(
            "invalid adb packet magic for {}",
            String::from_utf8_lossy(&command)
        ));
    }
    let mut payload = vec![0u8; payload_len];
    if payload_len > 0 {
        stream
            .read_exact(&mut payload)
            .map_err(|error| format_adb_read_error("payload", error))?;
    }
    let actual_checksum = payload
        .iter()
        .fold(0u32, |sum, byte| sum.wrapping_add(*byte as u32));
    if actual_checksum != checksum {
        return Err(format!(
            "invalid adb packet checksum for {}",
            String::from_utf8_lossy(&command)
        ));
    }
    Ok(AdbPacket {
        command,
        arg0,
        payload,
    })
}

fn format_adb_read_error(part: &str, error: std::io::Error) -> String {
    match error.kind() {
        ErrorKind::WouldBlock | ErrorKind::TimedOut => format!(
            "timed out waiting for adb packet {part} after {}s. If Android shows a USB debugging prompt for baas-tauri@android, approve it and retry.",
            ANDROID_ADBD_AUTH_TIMEOUT.as_secs()
        ),
        _ => format!("failed to read adb packet {part}: {error}"),
    }
}

/// Listen at the same private root that the Kotlin backend resolves before Python starts.
pub fn start_android_bootstrap_installer(app: &AppHandle) -> Result<(), String> {
    let directory = android_credential_dir(app)?;
    let root = directory.join("files").join("baas");
    // Migrate before starting the Python service, whose sync resource exposes setup.toml.
    migrate_android_credential(&root, &directory)?;
    crate::bootstrap_installer::start(root, directory)
}

fn android_credential_dir(app: &AppHandle) -> Result<PathBuf, String> {
    app.path()
        .app_local_data_dir()
        .map_err(|error| error.to_string())
}

fn migrate_android_credential(root: &Path, directory: &Path) -> Result<(), String> {
    let mut config = baas_updater::config::ConfigManager::load_from(root.join("setup.toml"))
        .map_err(|_| "Cannot read Android backend settings".to_string())?;
    baas_updater::mirrorc_credentials::migrate(&mut config, directory)
}

/// Returns the real Python bootstrap state and the live Rust git2 output.
#[tauri::command]
pub fn updater_get_startup_state(app: AppHandle) -> Result<Value, String> {
    let root = android_storage_root(&app)?;
    let config_path = root.join("setup.toml");
    let bootstrap = fs::read_to_string(root.join("android-bootstrap-status.json"))
        .ok()
        .and_then(|text| serde_json::from_str::<Value>(&text).ok());
    let installed = root.join("main.service.py").exists();
    // The picker is only offered before an install exists; an already installed
    // backend keeps its channel and changes it from Settings instead.
    let channel_selected = read_android_channel_selection(&root).is_some()
        || bootstrap
            .as_ref()
            .and_then(|status| status.get("channel"))
            .is_some()
        || installed;
    Ok(json!({
        "configPath": config_path,
        "config": mobile_config(&root, !baas_updater::mirrorc_credentials::load(&android_credential_dir(&app)?)?.is_empty()),
        "defaultInstallPath": "",
        "installPath": root,
        "portable": true,
        "baasRootExistsNonEmpty": installed,
        "platformUnsupported": false,
        "channel": android_persisted_channel(&root),
        "channelSelected": channel_selected,
        "bootstrap": bootstrap,
        "startupLog": app.path().app_cache_dir().ok()
            .and_then(|path| fs::read_to_string(path.join("android-startup.log")).ok()).unwrap_or_default(),
        "message": ANDROID_BACKEND_MESSAGE
    }))
}

/// Authorize one control operation in app-private storage. Only its random
/// identifier crosses loopback, even if another process owns the port.
fn request_android_control(
    app: &AppHandle,
    operation: &str,
    password: Option<&str>,
) -> Result<(), String> {
    let directory = app
        .path()
        .app_data_dir()
        .map_err(|err| err.to_string())?
        .join("files");
    let id = uuid::Uuid::new_v4().simple().to_string();
    let mut ticket = tempfile::Builder::new()
        .prefix(&format!(".baas-control-{id}"))
        .rand_bytes(0)
        .tempfile_in(directory)
        .map_err(|err| err.to_string())?;
    serde_json::to_writer(
        ticket.as_file_mut(),
        &json!({"operation": operation, "password": password}),
    )
    .map_err(|err| err.to_string())?;
    ticket.flush().map_err(|err| err.to_string())?;
    let response = minreq::post(format!("http://127.0.0.1:8190/android/{operation}"))
        .with_header("X-BAAS-Control", id)
        .with_max_redirects(0)
        .with_timeout(5)
        .send()
        .map_err(|err| err.to_string())?;
    if response.status_code != 200 || ticket.path().exists() {
        return Err("Android backend did not accept the private control request".into());
    }
    Ok(())
}

/// Restarts the embedded backend so a failed or channel-less bootstrap retries.
#[tauri::command]
pub async fn updater_restart_backend(app: AppHandle) -> Result<Value, String> {
    system_log(
        "INFO",
        "updater",
        "Android backend restart requested from the setup screen",
    );
    // The bootstrap owns its restart lifecycle: it exits its own process so the
    // foreground service starts a fresh install attempt. A second in-process
    // bootstrap would otherwise be refused by the claim guard.
    let scheduled = tauri::async_runtime::spawn_blocking(move || {
        let scheduled = request_android_control(&app, "bootstrap-restart", None).is_ok();
        ensure_android_backend_service(&app)?;
        Ok::<bool, String>(scheduled)
    })
    .await
    .map_err(|error| format!("Android backend restart worker failed: {error}"))??;
    Ok(json!({ "restartScheduled": scheduled }))
}

/// Persists the first-run channel choice and unblocks the waiting bootstrap.
#[tauri::command]
pub fn updater_select_channel(app: AppHandle, channel: String) -> Result<Value, String> {
    let parsed = UpdateChannel::parse(&channel).map_err(|error| error.message())?;
    let normalized = parsed.as_str().to_string();
    system_log(
        "INFO",
        "updater",
        format!("Android update channel selected: {normalized}"),
    );
    let root = android_storage_root(&app)?;
    fs::create_dir_all(&root).map_err(|error| error.to_string())?;
    let setup_path = ensure_android_setup_toml(&root)?;
    write_android_channel(&root, &setup_path, &normalized)?;
    Ok(json!({
        "channel": normalized,
        "channelSelected": true,
    }))
}

/// Returns the persisted channel, or the default for a fresh installation.
fn android_persisted_channel(root: &Path) -> String {
    read_setup_value(&root.join("setup.toml"), "channel")
        .filter(|value| UpdateChannel::parse(value).is_ok())
        .unwrap_or_else(|| UpdateChannel::default().as_str().to_string())
}

/// Reads the channel handshake file the Python bootstrap polls.
fn read_android_channel_selection(root: &Path) -> Option<String> {
    let text = fs::read_to_string(root.join("android-channel-selection.json")).ok()?;
    let value: Value = serde_json::from_str(&text).ok()?;
    let channel = value.get("channel")?.as_str()?.to_string();
    UpdateChannel::parse(&channel).ok()?;
    Some(channel)
}

/// Writes both the persisted channel and the bootstrap handshake file.
fn write_android_channel(root: &Path, setup_path: &Path, channel: &str) -> Result<(), String> {
    let current_sha = read_setup_value(setup_path, "current_baas_sha").unwrap_or_default();
    let current_cpp_sha = read_setup_value(setup_path, "current_baas_cpp_sha").unwrap_or_default();
    let remote_sha_method =
        read_setup_value(setup_path, "get_remote_sha_method").unwrap_or_default();
    let request = UpdaterConfigUpdateRequest {
        baas_root_path: Some(root.to_path_buf()),
        mirrorc_cdk: None,
        channel: Some(channel.to_string()),
        runtime_path: read_setup_value(setup_path, "runtime_path"),
        no_update: read_setup_value(setup_path, "no_update").and_then(|value| value.parse().ok()),
        git_backend: read_setup_value(setup_path, "git_backend"),
        transport: read_setup_value(setup_path, "transport"),
    };
    fs::write(
        setup_path,
        mobile_setup_toml(
            root,
            &request,
            &current_sha,
            &current_cpp_sha,
            &remote_sha_method,
        ),
    )
    .map_err(|error| error.to_string())?;
    fs::write(
        root.join("android-channel-selection.json"),
        serde_json::to_string_pretty(&json!({
            "channel": channel,
            "selectedAt": std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|elapsed| elapsed.as_secs_f64())
                .unwrap_or_default(),
        }))
        .map_err(|error| error.to_string())?,
    )
    .map_err(|error| error.to_string())
}

/// Performs the updater update config operation.
#[tauri::command]
pub fn updater_update_config(
    app: AppHandle,
    request: UpdaterConfigUpdateRequest,
) -> Result<Value, String> {
    system_log(
        "INFO",
        "updater",
        format!(
            "Android updater config change requested channel={:?} no_update={:?} cdk_present={}",
            request.channel,
            request.no_update,
            request
                .mirrorc_cdk
                .as_deref()
                .map(str::trim)
                .is_some_and(|value| !value.is_empty())
        ),
    );
    let root = android_storage_root(&app)?;
    fs::create_dir_all(&root).map_err(|error| error.to_string())?;
    let directory = android_credential_dir(&app)?;
    let mut manager =
        baas_updater::config::ConfigManager::load_from(ensure_android_setup_toml(&root)?)
            .map_err(|_| "Cannot read Android backend settings".to_string())?;
    baas_updater::mirrorc_credentials::migrate(&mut manager, &directory)?;
    // Saving only a key must not rewrite or reset any other setup fields.
    if request.baas_root_path.is_some()
        || request.channel.is_some()
        || request.no_update.is_some()
        || request.transport.is_some()
        || request.git_backend.is_some()
        || request.runtime_path.is_some()
    {
        if let Some(path) = request.baas_root_path {
            manager.config.paths.baas_root_path = path.to_string_lossy().into_owned();
        }
        if let Some(channel) = request.channel.as_deref() {
            manager.config.general.channel =
                UpdateChannel::parse(channel).map_err(|error| error.message())?;
        }
        if let Some(no_update) = request.no_update {
            manager.config.general.no_update = no_update;
        }
        if let Some(transport) = request.transport.as_deref() {
            manager.config.general.transport =
                baas_updater::config::BackendTransport::parse(transport)
                    .map_err(|error| error.message())?;
        }
        if let Some(backend) = request.git_backend.as_deref() {
            manager.config.general.git_backend =
                baas_updater::GitBackend::parse(backend).map_err(|error| error.message())?;
        }
        if let Some(runtime) = request.runtime_path {
            manager.config.python.runtime_path = runtime;
        }
        manager.save().map_err(|error| error.message())?;
    }
    if let Some(cdk) = request.mirrorc_cdk {
        baas_updater::mirrorc_credentials::store(&directory, &cdk)?;
    }
    Ok(mobile_config(
        &root,
        !baas_updater::mirrorc_credentials::load(&directory)?.is_empty(),
    ))
}

/// Performs the updater validate mirrorc cdk operation.
#[tauri::command]
pub async fn updater_validate_mirrorc_cdk(
    app: AppHandle,
    request: MirrorCValidateRequest,
) -> Result<baas_updater::mirrorc_validation::MirrorCValidateReport, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let root = android_storage_root(&app)?;
        let channel =
            android_requested_channel(request.channel.as_deref(), &root.join("setup.toml"))?;
        let cdk = match request.cdk {
            Some(cdk) => cdk,
            None => baas_updater::mirrorc_credentials::load(&android_credential_dir(&app)?)?,
        };
        Ok(baas_updater::mirrorc_validation::validate(&cdk, channel))
    })
    .await
    .map_err(|_| "MirrorChyan validation worker failed".to_string())?
}

/// Handles the tauri client check update workflow.
#[tauri::command]
pub async fn tauri_client_check_update(
    app: AppHandle,
    request: TauriClientUpdateRequest,
) -> Result<Value, String> {
    let current_version = request
        .current_version
        .filter(|value| !value.trim().is_empty())
        .map(|value| display_version(&value))
        .unwrap_or_else(|| display_version(&app.package_info().version.to_string()));
    let result = ANDROID_CLIENT_UPDATE_QUERY
        .run(
            current_version.clone(),
            ANDROID_UPDATE_QUERY_TIMEOUT,
            move |deadline| {
                // Declaration order ensures probe leases drop before their scope, including unwinding.
                let scope = QueryProbeScope::new();
                let probe = TimedAndroidUpdateEndpointProbe {
                    deadline,
                    _lease: scope.lease(),
                };
                tauri_client_check_update_blocking(app, current_version, deadline, &probe)
            },
        )
        .await;
    match &result {
        Ok(status) => system_log(
            "INFO",
            "client_update",
            format!(
                "Android APK check current={} latest={} updateAvailable={}",
                status["currentVersion"], status["version"], status["updateAvailable"]
            ),
        ),
        Err(error) => system_log(
            "WARNING",
            "client_update",
            format!("Android APK check failed: {error}"),
        ),
    }
    result
}

fn tauri_client_check_update_blocking(
    app: AppHandle,
    current_version: String,
    deadline: QueryDeadline,
    probe: &TimedAndroidUpdateEndpointProbe,
) -> Result<Value, String> {
    let endpoints = TAURI_UPDATE_ENDPOINTS
        .iter()
        .map(|endpoint| endpoint.to_string())
        .collect::<Vec<_>>();
    let probes = endpoints
        .iter()
        .map(|endpoint| (endpoint.clone(), endpoint.clone()))
        .collect::<Vec<_>>();
    let ranking_path = android_storage_root(&app)?
        .join(".baas-updater")
        .join("source-ranking")
        .join("tauri-client.json");
    let mut selector =
        SourceSelector::load(Some(&ranking_path), &endpoints).map_err(|error| error.message())?;
    loop {
        deadline.remaining()?;
        let endpoint = selector
            .next_source(
                &probes,
                probe,
                &baas_updater::NoopOutput,
                "Android client update",
            )
            .map_err(|error| error.message())?;
        match fetch_android_update_metadata_before(&endpoint, deadline) {
            Ok(update) => {
                let update_url = update.package.as_ref().map(|package| package.url.as_str());
                let update_available = update_url.is_some()
                    && compare_versions(&update.version, &current_version).is_gt();
                selector
                    .mark_succeeded(&endpoint)
                    .map_err(|error| error.message())?;
                return Ok(json!({
                    "updateAvailable": update_available,
                    "checking": false,
                    "currentVersion": current_version,
                    "version": update.version,
                    "body": update.notes,
                    "date": update.date,
                    "url": update_url,
                    "endpoint": endpoint,
                    "androidPackageAvailable": update_url.is_some(),
                    "lastChecked": current_time_millis(),
                    "error": null
                }));
            }
            Err(_) => selector
                .mark_failed(&endpoint)
                .map_err(|error| error.message())?,
        }
    }
}

/// Downloads, verifies, and hands an Android client update to the system package installer.
#[tauri::command]
pub async fn tauri_client_download_and_install(
    app: AppHandle,
    on_event: Channel<ClientUpdateEvent>,
) -> Result<bool, String> {
    system_log(
        "INFO",
        "client_update",
        "Checking and downloading Android APK",
    );
    tauri::async_runtime::spawn_blocking(move || {
        tauri_client_download_and_install_blocking(app, on_event)
    })
    .await
    .map_err(|error| format!("Android client update worker failed: {error}"))?
    .inspect(|requested| {
        system_log(
            "INFO",
            "client_update",
            format!("Android APK installer requested={requested}"),
        )
    })
    .inspect_err(|error| {
        system_log(
            "ERROR",
            "client_update",
            format!("Android APK update failed: {error}"),
        )
    })
}

fn tauri_client_download_and_install_blocking(
    app: AppHandle,
    on_event: Channel<ClientUpdateEvent>,
) -> Result<bool, String> {
    let current_version = display_version(&app.package_info().version.to_string());
    let endpoints = TAURI_UPDATE_ENDPOINTS
        .iter()
        .map(|endpoint| endpoint.to_string())
        .collect::<Vec<_>>();
    let probes = endpoints
        .iter()
        .map(|endpoint| (endpoint.clone(), endpoint.clone()))
        .collect::<Vec<_>>();
    let ranking_path = android_storage_root(&app)?
        .join(".baas-updater")
        .join("source-ranking")
        .join("tauri-client.json");
    let mut selector =
        SourceSelector::load(Some(&ranking_path), &endpoints).map_err(|error| error.message())?;

    let update_dir = app
        .path()
        .app_cache_dir()
        .map_err(|e| e.to_string())?
        .join("client-update");
    fs::create_dir_all(&update_dir).map_err(|error| error.to_string())?;
    let encoded_key = app
        .config()
        .plugins
        .0
        .get("updater")
        .and_then(|config| config.get("pubkey"))
        .and_then(Value::as_str)
        .ok_or("Missing Android update public key")?;
    let key = public_key(encoded_key)?;
    let mut last_error = None;

    let package_path = loop {
        let endpoint = selector
            .next_source(
                &probes,
                &AndroidUpdateEndpointProbe,
                &baas_updater::NoopOutput,
                "Android client update",
            )
            .map_err(|error| last_error.take().unwrap_or_else(|| error.message()))?;
        let attempt = (|| {
            let release = fetch_android_update_metadata(&endpoint).map_err(PackageError::Source)?;
            if !compare_versions(&release.version, &current_version).is_gt() {
                return Ok(None);
            }
            let package = release.package.ok_or_else(|| {
                PackageError::Source("Release has no APK for this Android architecture".to_owned())
            })?;
            let path = update_dir.join(format!("baas-{}.apk", release.version));
            // A cancelled installer or a trip to Settings can reuse this download.
            // Verify the cache against the current manifest on every handoff.
            if let Ok(file) = fs::File::open(&path) {
                if copy_verified_apk(file, std::io::sink(), &key, &package.signature, |_| {})
                    .is_ok()
                {
                    return Ok(Some(path));
                }
            }
            download_android_apk(&package, &key, &update_dir, &path, &on_event)?;
            Ok(Some(path))
        })();

        match attempt {
            Ok(path) => {
                selector
                    .mark_succeeded(&endpoint)
                    .map_err(|error| error.message())?;
                break path;
            }
            Err(PackageError::Storage(error)) => return Err(error.to_string()),
            Err(PackageError::Source(error)) => {
                system_log(
                    "WARNING",
                    "client_update",
                    format!("Android client update from {endpoint} failed: {error}"),
                );
                last_error = Some(error);
                selector
                    .mark_failed(&endpoint)
                    .map_err(|error| error.message())?;
            }
        }
    };

    let Some(path) = package_path else {
        return Ok(false);
    };
    let path = path
        .to_str()
        .ok_or("Android update path is not valid UTF-8")?;
    // Permission prompts and installer errors are local. Retrying a mirror cannot fix them.
    crate::backend_service::install_package(&app, path)?;
    let _ = on_event.send(ClientUpdateEvent::Finished);
    Ok(true)
}

fn download_android_apk(
    package: &Package,
    key: &minisign_verify::PublicKey,
    update_dir: &Path,
    destination: &Path,
    on_event: &Channel<ClientUpdateEvent>,
) -> Result<(), PackageError> {
    let response = minreq::get(&package.url)
        .with_header("cache-control", "no-cache")
        .with_timeout(600)
        .send_lazy()
        .map_err(|e| PackageError::Source(e.to_string()))?;
    if !(200..300).contains(&response.status_code) || !response.url.starts_with("https://") {
        return Err(PackageError::Source(format!(
            "Android update download requires a successful HTTPS response (HTTP {})",
            response.status_code
        )));
    }
    let content_length = response
        .headers
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case("content-length"))
        .and_then(|(_, value)| value.parse().ok());
    let _ = on_event.send(ClientUpdateEvent::Started { content_length });
    let mut file = tempfile::NamedTempFile::new_in(update_dir).map_err(PackageError::Storage)?;
    copy_verified_apk(
        response,
        &mut file,
        key,
        &package.signature,
        |chunk_length| {
            let _ = on_event.send(ClientUpdateEvent::Progress { chunk_length });
        },
    )?;
    file.persist(destination)
        .map_err(|e| PackageError::Storage(e.error))?;
    Ok(())
}

/// Handles the fetch android update metadata workflow.
fn fetch_android_update_metadata(endpoint: &str) -> Result<Release, String> {
    fetch_android_update_metadata_with_timeout(endpoint, 15)
}

fn fetch_android_update_metadata_before(
    endpoint: &str,
    deadline: QueryDeadline,
) -> Result<Release, String> {
    // minreq's timeout uses whole seconds. Round up, never start a request after the deadline,
    // and retain the existing 15-second per-source cap. This is not a hard git2 cancellation.
    let remaining = deadline.remaining()?;
    let seconds = remaining.as_secs() + u64::from(remaining.subsec_nanos() != 0);
    fetch_android_update_metadata_with_timeout(endpoint, seconds.clamp(1, 15))
}

fn fetch_android_update_metadata_with_timeout(
    endpoint: &str,
    seconds: u64,
) -> Result<Release, String> {
    let response = minreq::get(endpoint)
        .with_header("cache-control", "no-cache")
        .with_header("accept", "application/json")
        .with_timeout(seconds)
        .send()
        .map_err(|error| error.to_string())?;
    if !(200..300).contains(&response.status_code) {
        return Err(format!(
            "{} returned HTTP {} {}",
            endpoint, response.status_code, response.reason_phrase
        ));
    }
    let metadata = serde_json::from_str(response.as_str().map_err(|error| error.to_string())?)
        .map_err(|error| error.to_string())?;
    Release::parse(&metadata, std::env::consts::ARCH)
}

/// Android shares the metadata engine and supplies its existing rustls HTTP client.
#[tauri::command]
pub async fn updater_get_commit_history(
    app: AppHandle,
    request: baas_updater::history::HistoryRequest,
) -> Result<baas_updater::history::HistoryReport, String> {
    let root = android_storage_root(&app)?;
    // Reading history also works before the backend has created its setup file.
    let setup_path = root.join("setup.toml");
    let configured = android_requested_channel(None, &setup_path)?;
    let channel = request.channel.unwrap_or(configured);
    let current = (channel == configured)
        .then(|| read_setup_value(&setup_path, "current_baas_sha"))
        .flatten();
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
            |url| {
                use baas_updater::history::{HistoryHttpResponse, HistoryIssue};
                let response = minreq::get(url)
                    .with_header("User-Agent", "BAAS-commit-history")
                    .with_header("Accept", "application/vnd.github+json")
                    .with_header("X-GitHub-Api-Version", "2022-11-28")
                    .with_timeout(8)
                    .with_max_redirects(0)
                    .send_lazy()
                    .map_err(|_| HistoryIssue::Offline)?;
                let status = response.status_code;
                let has_more = response.headers.iter().any(|(name, value)| {
                    name.eq_ignore_ascii_case("link") && value.contains("rel=\"next\"")
                });
                let mut body = Vec::new();
                response
                    .take(2 * 1024 * 1024 + 1)
                    .read_to_end(&mut body)
                    .map_err(|_| HistoryIssue::Offline)?;
                if body.len() > 2 * 1024 * 1024 {
                    return Err(HistoryIssue::Unavailable);
                }
                Ok(HistoryHttpResponse {
                    status,
                    has_more,
                    body,
                })
            },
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
) -> Result<Value, String> {
    let key = request
        .channel
        .as_deref()
        .unwrap_or_default()
        .trim()
        .to_string();
    let result = ANDROID_BACKEND_UPDATE_QUERY
        .run(key, ANDROID_UPDATE_QUERY_TIMEOUT, move |deadline| {
            updater_check_version_blocking(app, request, deadline)
        })
        .await;
    match &result {
        Ok(status) => system_log(
            "INFO",
            "updater",
            format!(
                "Android backend check local={} remote={} updateAvailable={}",
                status["local"], status["remote"], status["updateAvailable"]
            ),
        ),
        Err(error) => system_log(
            "WARNING",
            "updater",
            format!("Android backend check failed: {error}"),
        ),
    }
    result
}

fn updater_check_version_blocking(
    app: AppHandle,
    request: UpdaterVersionCheckRequest,
    deadline: QueryDeadline,
) -> Result<Value, String> {
    system_log(
        "DEBUG",
        "updater",
        format!(
            "Android backend version check requested channel={:?}",
            request.channel
        ),
    );
    let root = android_storage_root(&app)?;
    let setup_path = ensure_android_setup_toml(&root)?;
    let channel = android_requested_channel(request.channel.as_deref(), &setup_path)?;
    let local = read_setup_value(&setup_path, "current_baas_sha")
        .filter(|value| !value.trim().is_empty())
        .or_else(|| android_repository_local_sha(&root, RepositoryKind::Main).ok());
    let preferred_method = normalize_android_sha_method(
        &read_setup_value(&setup_path, "get_remote_sha_method").unwrap_or_default(),
    );
    let use_mirror = baas_updater::mirrorc::supports_mirror_package(RepositoryKind::Main, channel)
        && (!baas_updater::mirrorc_credentials::load(&android_credential_dir(&app)?)?.is_empty()
            || preferred_method == "mirrorc");
    let (method, remote) = if use_mirror {
        (
            "mirrorc".to_string(),
            baas_updater::mirrorc_validation::remote_version_with_timeout(
                channel,
                deadline.remaining()?,
            )?,
        )
    } else {
        android_first_remote_sha(&root, channel, &preferred_method, deadline)?
    };
    Ok(json!({
        "local": local,
        "remote": remote,
        "updateAvailable": local.as_deref() != Some(remote.as_str()),
        "channel": channel.as_str(),
        "method": method
    }))
}

/// Verifies the updater test sha methods behavior.
#[tauri::command]
pub async fn updater_test_sha_methods(
    app: AppHandle,
    request: UpdaterShaTestRequest,
) -> Result<Value, String> {
    system_log(
        "INFO",
        "updater",
        "Android SHA connectivity tests requested",
    );
    let root = android_storage_root(&app)?;
    let setup_path = ensure_android_setup_toml(&root)?;
    let channel = android_requested_channel(request.channel.as_deref(), &setup_path)?;
    let timeout = sha_test_timeout(request.timeout);
    let mut tasks = JoinSet::new();
    for (order, (name, url)) in android_sha_method_sources(channel).into_iter().enumerate() {
        let root = root.clone();
        tasks.spawn(run_android_sha_probe(
            root,
            channel,
            name,
            order as i32,
            url,
            timeout,
        ));
    }

    let mut results = Vec::new();
    while let Some(result) = tasks.join_next().await {
        results.push(result.map_err(|error| error.to_string())?);
    }
    Ok(json!(results))
}

/// Verifies the updater test sha method behavior.
#[tauri::command]
pub async fn updater_test_sha_method(
    app: AppHandle,
    request: UpdaterSingleShaTestRequest,
) -> Result<Value, String> {
    system_log(
        "DEBUG",
        "updater",
        format!(
            "Android SHA connectivity test requested method={}",
            request.method
        ),
    );
    let root = android_storage_root(&app)?;
    let setup_path = ensure_android_setup_toml(&root)?;
    let channel = android_requested_channel(request.channel.as_deref(), &setup_path)?;
    let timeout = sha_test_timeout(request.timeout);
    let name = request.method.trim().to_string();
    let (order, url) = android_sha_method_sources(channel)
        .into_iter()
        .enumerate()
        .find(|(_, (method, _))| method == &name)
        .map(|(index, (_, url))| (index as i32, url))
        .unwrap_or((-1, None));
    Ok(run_android_sha_probe(root, channel, name, order, url, timeout).await)
}

/// Performs the updater start workflow operation.
#[tauri::command]
pub fn updater_start_workflow(
    app: AppHandle,
    request: UpdaterWorkflowRequest,
    manager: State<'_, AndroidUpdaterTermManager>,
) -> Result<Value, String> {
    system_log(
        "INFO",
        "updater",
        format!(
            "Android updater workflow requested launch={:?}",
            request.launch
        ),
    );
    let root = android_storage_root(&app)?;
    fs::create_dir_all(&root).map_err(|error| error.to_string())?;
    let setup_path = ensure_android_setup_toml(&root)?;
    let install_path = request
        .install_path
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or(root);
    let credential_dir = android_credential_dir(&app)?;
    let session = manager.start(
        app,
        WorkflowOptions {
            mirrorc_credential_dir: Some(credential_dir),
            config_path: Some(setup_path),
            install_path: Some(install_path),
            launch: request.launch.unwrap_or(false),
            pipe_name: None,
        },
    )?;
    serde_json::to_value(session).map_err(|error| error.to_string())
}

/// Performs the updater reset backend auth and restart operation.
#[tauri::command]
pub async fn updater_reset_backend_auth_and_restart(
    app: tauri::AppHandle,
    password: Option<String>,
) -> Result<Value, String> {
    system_log(
        "WARNING",
        "backend_auth",
        "Android backend authentication reset requested",
    );
    tauri::async_runtime::spawn_blocking(move || {
        let _ = ensure_android_backend_service(&app)?;
        if let Some(password) = password.as_deref() {
            request_android_control(&app, "reset-auth", Some(password))?;
        }
        Ok(json!({
            "base_backend_addr": "127.0.0.1",
            "base_backend_port": 8190,
            "restarted": false,
            "restart_deferred": true
        }))
    })
    .await
    .map_err(|error| format!("Android backend service startup worker failed: {error}"))?
}

/// Starts the Android backend and configures its selected local transport.
#[tauri::command]
pub async fn backend_transport_start(
    app: tauri::AppHandle,
    transport: State<'_, crate::ConfigureTransport>,
    mode: String,
) -> Result<Value, String> {
    if mode != "websocket" && mode != "pipe" {
        return Err(format!("Unsupported Android backend transport: {mode}"));
    }
    let transport_app = app.clone();
    let worker_mode = mode.clone();
    let service = tauri::async_runtime::spawn_blocking(move || {
        persist_android_transport(&app, &worker_mode)?;
        ensure_android_backend_service(&app)
    })
    .await
    .map_err(|error| format!("Android backend transport startup worker failed: {error}"))??;
    tauri::async_runtime::spawn_blocking(wait_for_android_backend_health)
        .await
        .map_err(|error| format!("Android backend readiness task failed: {error}"))??;
    (transport.0)(
        &transport_app,
        (mode == "pipe").then_some(service.pipe_path),
    )?;
    Ok(serde_json::json!({
        "baseBackendAddr": "127.0.0.1",
        "baseBackendPort": 8190,
        "restarted": true,
    }))
}

/// Persists the selected transport without resetting the remaining Android setup fields.
fn persist_android_transport(app: &tauri::AppHandle, transport: &str) -> Result<(), String> {
    let root = android_storage_root(app)?;
    fs::create_dir_all(&root).map_err(|error| error.to_string())?;
    let setup_path = ensure_android_setup_toml(&root)?;
    let request = UpdaterConfigUpdateRequest {
        baas_root_path: Some(root.clone()),
        mirrorc_cdk: None,
        channel: read_setup_value(&setup_path, "channel"),
        runtime_path: read_setup_value(&setup_path, "runtime_path"),
        no_update: read_setup_value(&setup_path, "no_update")
            .and_then(|value| value.parse::<bool>().ok()),
        git_backend: read_setup_value(&setup_path, "git_backend"),
        transport: Some(transport.to_string()),
    };
    let current_sha = read_setup_value(&setup_path, "current_baas_sha").unwrap_or_default();
    let current_cpp_sha = read_setup_value(&setup_path, "current_baas_cpp_sha").unwrap_or_default();
    let remote_sha_method =
        read_setup_value(&setup_path, "get_remote_sha_method").unwrap_or_default();
    fs::write(
        setup_path,
        mobile_setup_toml(
            &root,
            &request,
            &current_sha,
            &current_cpp_sha,
            &remote_sha_method,
        ),
    )
    .map_err(|error| error.to_string())
}

/// Performs the updater abort workflow operation.
#[tauri::command]
pub fn updater_abort_workflow(
    request: Option<WorkflowAbortRequest>,
    manager: State<'_, AndroidUpdaterTermManager>,
) -> Result<AndroidWorkflowAbortReport, String> {
    let _cleanup_requested = request.as_ref().and_then(|request| request.cleanup);
    manager.abort(AndroidWorkflowAbortRequest {
        emit_events: request
            .and_then(|request| request.emit_events)
            .unwrap_or(true),
    })
}

/// Performs the updater terminal snapshot operation.
#[tauri::command]
pub fn updater_terminal_snapshot(
    manager: State<'_, AndroidUpdaterTermManager>,
) -> Result<AndroidTerminalSnapshot, String> {
    manager.snapshot()
}

/// Performs the updater resize term operation.
#[tauri::command]
pub fn updater_resize_term(
    manager: State<'_, AndroidUpdaterTermManager>,
    rows: u16,
    cols: u16,
) -> Result<(), String> {
    manager.resize(rows, cols)
}

/// Handles the shortcut apply bindings workflow.
#[tauri::command]
pub fn shortcut_apply_bindings(
    bindings: Vec<ShortcutBindingRequest>,
) -> ShortcutRegistrationReport {
    ShortcutRegistrationReport {
        registered: Vec::new(),
        rejected: bindings
            .into_iter()
            .filter(|binding| binding.enabled)
            .map(|binding| ShortcutRejectedBinding {
                id: binding.id,
                config_id: binding.config_id,
                accelerator: binding.accelerator,
                reason: "Global shortcuts are not supported on Android.".to_string(),
            })
            .collect(),
    }
}

/// Performs the open main devtools operation.
#[tauri::command]
pub fn open_main_devtools(_app: AppHandle) -> Result<(), String> {
    Ok(())
}

/// Handles the android requested channel workflow.
fn android_requested_channel(
    requested: Option<&str>,
    setup_path: &Path,
) -> Result<UpdateChannel, String> {
    let value = requested
        .filter(|value| !value.trim().is_empty())
        .map(ToOwned::to_owned)
        .or_else(|| read_setup_value(setup_path, "channel"))
        .unwrap_or_else(|| UpdateChannel::default().as_str().to_string());
    UpdateChannel::parse(&value).map_err(|error| error.message())
}

/// Returns the normalize android sha method result.
fn normalize_android_sha_method(value: &str) -> String {
    match value.trim() {
        "" | "git2" | "git_cli" | "auto" => "github".to_string(),
        other => other.to_string(),
    }
}

/// Handles the android first remote sha workflow.
fn android_first_remote_sha(
    root: &Path,
    channel: UpdateChannel,
    preferred_method: &str,
    deadline: QueryDeadline,
) -> Result<(String, String), String> {
    let methods = android_sha_method_sources(channel);
    let mut ordered = Vec::new();
    if methods
        .iter()
        .any(|(name, url)| name == preferred_method && url.is_some())
    {
        ordered.push(preferred_method.to_string());
    }
    for (name, url) in &methods {
        if url.is_some() && !ordered.iter().any(|item| item == name) {
            ordered.push(name.clone());
        }
    }

    let mut last_error = None;
    for method in ordered {
        let Some((_, Some(url))) = methods.iter().find(|(name, _)| name == &method) else {
            continue;
        };
        deadline.remaining()?;
        match android_repository_remote_sha(root, RepositoryKind::Main, channel, url) {
            Ok(sha) => return Ok((method, sha)),
            Err(error) => last_error = Some(error.message()),
        }
    }
    Err(last_error.unwrap_or_else(|| "no git source configured".to_string()))
}

/// Verifies the sha test timeout behavior.
fn sha_test_timeout(timeout: Option<f64>) -> Duration {
    Duration::from_secs_f64(
        timeout
            .unwrap_or(SHA_TEST_TIMEOUT_SECONDS)
            .clamp(0.1, SHA_TEST_TIMEOUT_SECONDS),
    )
}

/// Performs the run android sha probe operation.
async fn run_android_sha_probe(
    root: PathBuf,
    channel: UpdateChannel,
    name: String,
    order: i32,
    url: Option<String>,
    timeout: Duration,
) -> Value {
    let start = Instant::now();
    let worker_name = name.clone();
    let worker = tauri::async_runtime::spawn_blocking(move || {
        let result = if worker_name == "mirrorc" {
            baas_updater::mirrorc_validation::remote_version_with_timeout(channel, timeout)
        } else if let Some(url) = url {
            android_repository_remote_sha(&root, RepositoryKind::Main, channel, &url)
                .map_err(|error| error.message())
        } else {
            Err("Unknown SHA source".into())
        };
        let success = result.is_ok();
        json!({
            "success": success,
            "name": worker_name,
            "order": if success { order } else { -1 },
            "duration": start.elapsed().as_secs_f64(),
            "value": result.as_ref().ok(),
            "error": result.as_ref().err()
        })
    });

    match time::timeout(timeout, worker).await {
        Ok(Ok(result)) => result,
        Ok(Err(error)) => json!({
            "success": false,
            "name": name,
            "order": -1,
            "duration": start.elapsed().as_secs_f64(),
            "value": null,
            "error": error.to_string()
        }),
        Err(_) => json!({
            "success": false,
            "name": name,
            "order": -1,
            "duration": timeout.as_secs_f64(),
            "value": null,
            "error": format!("remote SHA probe timed out after {:.1}s", timeout.as_secs_f64())
        }),
    }
}

/// Handles the android sha method sources workflow.
fn android_sha_method_sources(channel: UpdateChannel) -> Vec<(String, Option<String>)> {
    let urls = repository_urls(RepositoryKind::Main, channel);
    vec![
        ("github".to_string(), urls.first().cloned()),
        ("mirrorc".to_string(), None),
        ("cnb".to_string(), find_url(&urls, "cnb.cool")),
        ("gitee".to_string(), find_url(&urls, "gitee.com")),
        ("gitcode".to_string(), find_url(&urls, "gitcode.com")),
        (
            "github_proxy_v4".to_string(),
            find_url(&urls, "v4.gh-proxy.org"),
        ),
        (
            "github_proxy_v6".to_string(),
            find_url(&urls, "v6.gh-proxy.org"),
        ),
        (
            "github_proxy_cdn".to_string(),
            find_url(&urls, "cdn.gh-proxy.org"),
        ),
        ("gh_proxy".to_string(), find_url(&urls, "://gh-proxy.org")),
        ("sevencdn".to_string(), find_url(&urls, "gh.sevencdn.com")),
        ("githubfast".to_string(), find_url(&urls, "githubfast.com")),
    ]
}

/// Returns the find url result.
fn find_url(urls: &[String], needle: &str) -> Option<String> {
    urls.iter().find(|url| url.contains(needle)).cloned()
}

/// Handles the android storage root workflow.
fn android_storage_root(app: &AppHandle) -> Result<PathBuf, String> {
    let app_data_dir = app
        .path()
        .app_data_dir()
        .map_err(|error| error.to_string())?;
    let marker_path = app_data_dir.join("files").join(ANDROID_STORAGE_ROOT_MARKER);
    if let Ok(value) = fs::read_to_string(&marker_path) {
        let trimmed = value.trim();
        if !trimmed.is_empty() {
            return Ok(PathBuf::from(trimmed));
        }
    }

    Ok(app_data_dir.join("files").join("baas"))
}

/// Handles the current time millis workflow.
fn current_time_millis() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_millis())
        .unwrap_or_default()
}

/// Builds a public configuration snapshot without including the private download credential.
fn mobile_config(root: &Path, cdk_configured: bool) -> Value {
    let channel = android_persisted_channel(root);
    let setup = root.join("setup.toml");
    let no_update = android_no_update(root, None);
    let git_backend = read_setup_value(&setup, "git_backend").unwrap_or_else(|| "git2".to_string());
    let runtime_path = read_setup_value(&setup, "runtime_path")
        .unwrap_or_else(|| "embedded-python-3.9".to_string());
    let persisted_transport = read_setup_value(&root.join("setup.toml"), "transport");
    let transport = persisted_transport
        .as_deref()
        .filter(|value| matches!(*value, "websocket" | "pipe"))
        .unwrap_or("pipe")
        .to_string();

    json!({
        "general": {
            "transport": transport,
            "channel": channel,
            "mirrorc_cdk_configured": cdk_configured,
            "no_update": no_update,
            "launch": true,
            "git_backend": git_backend,
            "current_baas_sha": read_setup_value(&setup, "current_baas_sha").unwrap_or_default()
        },
        "paths": {
            "baas_root_path": root
        },
        "python": {
            "runtime_path": runtime_path
        },
        "android": {
            "embedded_python": true,
            "uses_uv": false,
            "backend_install_source": if cdk_configured && channel == "stable" { "mirrorc" } else { "rust_git2" },
            "message": ANDROID_BACKEND_MESSAGE
        }
    })
}

fn android_no_update(root: &Path, requested: Option<bool>) -> bool {
    requested.unwrap_or_else(|| {
        read_setup_value(&root.join("setup.toml"), "no_update")
            .and_then(|value| value.parse().ok())
            .unwrap_or(false)
    })
}

/// Handles the mobile setup toml workflow.
fn mobile_setup_toml(
    root: &Path,
    request: &UpdaterConfigUpdateRequest,
    current_sha: &str,
    current_cpp_sha: &str,
    remote_sha_method: &str,
) -> String {
    let persisted_channel = read_setup_value(&root.join("setup.toml"), "channel");
    let channel = request
        .channel
        .as_deref()
        .or(persisted_channel.as_deref())
        .filter(|value| UpdateChannel::parse(value).is_ok())
        .unwrap_or(UpdateChannel::default().as_str());
    let no_update = android_no_update(root, request.no_update);
    let git_backend = request.git_backend.as_deref().unwrap_or("git2");
    let requested_transport = request
        .transport
        .as_deref()
        .filter(|value| matches!(*value, "websocket" | "pipe"))
        .unwrap_or("pipe");
    let runtime_path = request
        .runtime_path
        .as_deref()
        .unwrap_or("embedded-python-3.9");
    let baas_root = request
        .baas_root_path
        .as_deref()
        .unwrap_or(root)
        .to_string_lossy();

    format!(
        "schema_version = 1\n\n\
         [general]\n\
         transport = \"{}\"\n\
         mirrorc_cdk = \"\"\n\
         channel = \"{}\"\n\
         current_baas_sha = \"{}\"\n\
         current_baas_cpp_sha = \"{}\"\n\
         get_remote_sha_method = \"{}\"\n\
         launch = true\n\
         force_launch = false\n\
         debug = false\n\
         no_update = {}\n\
         git_backend = \"{}\"\n\
         source_list = []\n\n\
         [paths]\n\
         baas_root_path = \"{}\"\n\
         tmp_path = \"tmp\"\n\
         toolkit_path = \"toolkit\"\n\n\
         [python]\n\
         runtime_path = \"{}\"\n\
         python_version = \"3.9.0\"\n\n\
         [repositories]\n\
         main_sources = []\n\
         cpp_sources = []\n",
        escape_toml_string(requested_transport),
        escape_toml_string(channel),
        escape_toml_string(current_sha),
        escape_toml_string(current_cpp_sha),
        escape_toml_string(remote_sha_method),
        no_update,
        escape_toml_string(git_backend),
        escape_toml_string(&baas_root),
        escape_toml_string(runtime_path),
    )
}

/// Performs the ensure android setup toml operation.
fn ensure_android_setup_toml(root: &Path) -> Result<PathBuf, String> {
    let setup_path = root.join("setup.toml");
    if setup_path.exists() {
        return Ok(setup_path);
    }
    let request = UpdaterConfigUpdateRequest {
        baas_root_path: Some(root.to_path_buf()),
        mirrorc_cdk: None,
        channel: None,
        runtime_path: Some("embedded-python-3.9".to_string()),
        no_update: Some(false),
        git_backend: Some("git2".to_string()),
        transport: Some("pipe".to_string()),
    };
    fs::write(
        &setup_path,
        mobile_setup_toml(root, &request, "", "", "github"),
    )
    .map_err(|error| error.to_string())?;
    Ok(setup_path)
}

/// Ensures the dedicated Android foreground service is running.
fn ensure_android_backend_service(
    app: &tauri::AppHandle,
) -> Result<crate::backend_service::AndroidBackendServiceInfo, String> {
    crate::backend_service::ensure_started(app)
}

/// Waits until the restarted Android backend accepts HTTP requests.
fn wait_for_android_backend_health() -> Result<(), String> {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    let mut last_error = String::new();
    while std::time::Instant::now() < deadline {
        match minreq::get("http://127.0.0.1:8190/health")
            .with_timeout(1)
            .send()
        {
            Ok(response) if (200..300).contains(&response.status_code) => return Ok(()),
            Ok(response) => last_error = format!("HTTP {}", response.status_code),
            Err(error) => last_error = error.to_string(),
        }
        std::thread::sleep(std::time::Duration::from_millis(250));
    }
    Err(format!(
        "Android backend did not become ready within 20 seconds: {last_error}"
    ))
}

/// Returns the read setup value result.
fn read_setup_value(path: &Path, key: &str) -> Option<String> {
    let prefix = format!("{key} = ");
    let content = fs::read_to_string(path).ok()?;
    content.lines().find_map(|line| {
        let value = line.trim().strip_prefix(&prefix)?.trim();
        if matches!(value, "true" | "false") {
            return Some(value.to_string());
        }
        value
            .strip_prefix('"')
            .and_then(|value| value.strip_suffix('"'))
            .map(|value| value.replace("\\\"", "\"").replace("\\\\", "\\"))
    })
}

/// Handles the escape toml string workflow.
fn escape_toml_string(value: &str) -> String {
    value.replace('\\', "\\\\").replace('"', "\\\"")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Handles the android setup keeps backend launch enabled workflow.
    #[test]
    fn android_setup_keeps_backend_launch_enabled() {
        let root = Path::new("/storage/emulated/0/Android/data/io.github.kiramei.baas_tauri");
        let request = UpdaterConfigUpdateRequest {
            baas_root_path: Some(root.to_path_buf()),
            mirrorc_cdk: None,
            channel: Some("dev".to_string()),
            runtime_path: Some("embedded-python-3.9".to_string()),
            no_update: Some(false),
            git_backend: Some("auto".to_string()),
            transport: Some("pipe".to_string()),
        };

        let setup = mobile_setup_toml(root, &request, "main-sha", "cpp-sha", "github");

        assert!(setup.contains("launch = true"));
        assert!(setup.contains("git_backend = \"auto\""));
        assert!(setup.contains("transport = \"pipe\""));
        assert!(setup.contains("current_baas_sha = \"main-sha\""));
        assert!(setup.contains("current_baas_cpp_sha = \"cpp-sha\""));
    }

    #[test]
    fn android_backend_config_defaults_to_stable_and_preserves_saved_update_preferences() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let path = ensure_android_setup_toml(root).unwrap();
        assert_eq!(
            android_requested_channel(None, &path).unwrap(),
            UpdateChannel::Stable
        );
        assert_eq!(mobile_config(root, false)["general"]["channel"], "stable");

        fs::write(&path, "[general]\nchannel = \"dev\"\nno_update = true\n").unwrap();
        assert_eq!(mobile_config(root, false)["general"]["channel"], "dev");
        assert_eq!(mobile_config(root, false)["general"]["no_update"], true);
        write_android_channel(root, &path, "stable").unwrap();
        assert_eq!(mobile_config(root, false)["general"]["channel"], "stable");
        assert_eq!(mobile_config(root, false)["general"]["no_update"], true);
    }

    #[test]
    fn finds_android_game_root_task() {
        let stack_dump = "RootTask id=55 bounds=[0,0][720,1280] displayId=0\n\
  taskId=55: io.github.kiramei.baas_tauri.dev/.MainActivity\n\n\
RootTask id=56 bounds=[0,0][1280,720] displayId=0\n\
  taskId=56: com.RoamingStar.BlueArchive.bilibili/com.tech.core.TechSplashActivity\n";

        assert_eq!(
            android_root_task_for_package(stack_dump, "com.RoamingStar.BlueArchive.bilibili"),
            Some(56)
        );
    }
}

/// Select a user-granted Android Storage Access Framework tree for profile import.
#[tauri::command]
pub async fn android_pick_profile_folder(app: AppHandle) -> Result<Option<String>, String> {
    crate::backend_service::pick_profile_folder(&app).await
}

/// Enumerate one directory inside the selected import tree off the IPC thread.
#[tauri::command]
pub async fn android_list_profile_folder(
    app: AppHandle,
    uri: String,
) -> Result<Vec<Value>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        crate::backend_service::list_profile_folder(&app, &uri)
    })
    .await
    .map_err(|error| format!("Android directory worker failed: {error}"))?
}
