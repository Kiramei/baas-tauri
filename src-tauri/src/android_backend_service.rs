use crate::mobile_plugin_ack::NativeVoidAck;
use tauri::{
    plugin::{Builder, PluginHandle, TauriPlugin},
    AppHandle, Manager, Runtime,
};

#[derive(serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AndroidBackendServiceInfo {
    pub pipe_path: String,
    pub video_stream_url: String,
    pub video_stream_token: String,
}

#[derive(serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AndroidGameStreamInfo {
    pub video_stream_url: String,
    pub video_stream_token: String,
}

#[derive(serde::Serialize)]
struct VideoStreamRequest {
    fps: u32,
    bitrate: u32,
}

#[derive(Debug, Clone, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AndroidGameInfo {
    pub package_name: String,
    pub label: String,
    pub icon_png_base64: String,
}

#[derive(Debug, Clone, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AndroidGameList {
    pub games: Vec<AndroidGameInfo>,
    pub shizuku_installed: bool,
    pub shizuku_running: bool,
    pub shizuku_granted: bool,
    pub shizuku_uid: Option<i32>,
}

#[derive(Debug, Clone, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AndroidGameScreenshot {
    pub png_base64: String,
}

#[derive(Debug, Clone, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AndroidGamePreview {
    pub jpeg_base64: String,
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct PackageRequest<'a> {
    package_name: &'a str,
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct GestureRequest<'a> {
    package_name: &'a str,
    x1: i32,
    y1: i32,
    x2: i32,
    y2: i32,
    duration_ms: u64,
}

#[derive(serde::Serialize)]
struct InstallPackageRequest<'a> {
    path: &'a str,
}

#[derive(Debug, Clone, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AndroidShizukuState {
    pub shizuku_installed: bool,
    pub shizuku_running: bool,
    pub shizuku_granted: bool,
    pub shizuku_uid: Option<i32>,
    pub shizuku_display_id: i32,
}

#[derive(serde::Serialize)]
struct ShizukuShellRequest<'a> {
    command: &'a str,
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct SystemBarsRequest<'a> {
    background_color: &'a str,
    dark_icons: bool,
}

#[derive(serde::Deserialize)]
struct ShizukuShellResult {
    output: String,
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct ShizukuDisplayRequest {
    width: u32,
    height: u32,
    density: u32,
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct ShizukuDisplayLaunchRequest<'a> {
    package_name: &'a str,
    display_id: i32,
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct ShizukuDisplayResult {
    display_id: i32,
    local_device_port: u16,
}

struct AndroidBackendService<R: Runtime>(PluginHandle<R>);

pub fn init<R: Runtime>() -> TauriPlugin<R> {
    Builder::new("android-backend-service")
        .setup(|app, api| {
            let handle = api
                .register_android_plugin("io.github.kiramei.baas_tauri", "BackendServicePlugin")?;
            app.manage(AndroidBackendService(handle));
            Ok(())
        })
        .build()
}

pub fn ensure_started<R: Runtime>(app: &AppHandle<R>) -> Result<AndroidBackendServiceInfo, String> {
    app.state::<AndroidBackendService<R>>()
        .0
        .run_mobile_plugin("ensureStarted", ())
        .map_err(|error| format!("failed to start Android backend service: {error}"))
}

pub fn list_games<R: Runtime>(app: &AppHandle<R>) -> Result<AndroidGameList, String> {
    app.state::<AndroidBackendService<R>>()
        .0
        .run_mobile_plugin("listGames", ())
        .map_err(|error| format!("failed to list installed Android games: {error}"))
}

pub fn launch_game<R: Runtime>(app: &AppHandle<R>, package_name: &str) -> Result<(), String> {
    app.state::<AndroidBackendService<R>>()
        .0
        .run_mobile_plugin::<NativeVoidAck>("launchGame", PackageRequest { package_name })
        .map(|_| ())
        .map_err(|error| format!("failed to launch Android game: {error}"))
}

pub fn game_screenshot<R: Runtime>(
    app: &AppHandle<R>,
    package_name: &str,
) -> Result<AndroidGameScreenshot, String> {
    app.state::<AndroidBackendService<R>>()
        .0
        .run_mobile_plugin("gameScreenshot", PackageRequest { package_name })
        .map_err(|error| format!("failed to capture Android game: {error}"))
}

pub fn game_preview<R: Runtime>(
    app: &AppHandle<R>,
    package_name: &str,
) -> Result<AndroidGamePreview, String> {
    app.state::<AndroidBackendService<R>>()
        .0
        .run_mobile_plugin("gamePreview", PackageRequest { package_name })
        .map_err(|error| format!("failed to capture Android game preview: {error}"))
}

pub fn game_stream_info<R: Runtime>(
    app: &AppHandle<R>,
    fps: u32,
    bitrate: u32,
) -> Result<AndroidGameStreamInfo, String> {
    app.state::<AndroidBackendService<R>>()
        .0
        .run_mobile_plugin("gameStreamInfo", VideoStreamRequest { fps, bitrate })
        .map_err(|error| format!("failed to open Android game stream: {error}"))
}

pub fn game_native_preview<R: Runtime>(
    app: &AppHandle<R>,
    request: serde_json::Value,
) -> Result<serde_json::Value, String> {
    app.state::<AndroidBackendService<R>>()
        .0
        .run_mobile_plugin("gameNativePreview", request)
        .map_err(|error| format!("failed to update native Android preview: {error}"))
}

pub fn game_fullscreen<R: Runtime>(
    app: &AppHandle<R>,
    request: serde_json::Value,
) -> Result<serde_json::Value, String> {
    app.state::<AndroidBackendService<R>>()
        .0
        .run_mobile_plugin("gameFullscreen", request)
        .map_err(|error| format!("failed to update fullscreen Android game: {error}"))
}

pub fn game_resume_automation<R: Runtime>(
    app: &AppHandle<R>,
    request: serde_json::Value,
) -> Result<serde_json::Value, String> {
    app.state::<AndroidBackendService<R>>()
        .0
        .run_mobile_plugin("gameResumeAutomation", request)
        .map_err(|error| format!("failed to resume Android automation: {error}"))
}

pub fn game_gesture<R: Runtime>(
    app: &AppHandle<R>,
    package_name: &str,
    start: (i32, i32),
    end: (i32, i32),
    duration_ms: u64,
) -> Result<(), String> {
    app.state::<AndroidBackendService<R>>()
        .0
        .run_mobile_plugin::<NativeVoidAck>(
            "gameGesture",
            GestureRequest {
                package_name,
                x1: start.0,
                y1: start.1,
                x2: end.0,
                y2: end.1,
                duration_ms,
            },
        )
        .map(|_| ())
        .map_err(|error| format!("failed to control Android game: {error}"))
}

pub fn share_launch_log<R: Runtime>(app: &AppHandle<R>, name: &str) -> Result<(), String> {
    app.state::<AndroidBackendService<R>>()
        .0
        .run_mobile_plugin::<NativeVoidAck>("shareLaunchLog", serde_json::json!({ "name": name }))
        .map(|_| ())
        .map_err(|error| format!("failed to share launch log: {error}"))
}

pub fn install_package<R: Runtime>(app: &AppHandle<R>, path: &str) -> Result<(), String> {
    app.state::<AndroidBackendService<R>>()
        .0
        .run_mobile_plugin::<NativeVoidAck>("installPackage", InstallPackageRequest { path })
        .map(|_| ())
        .map_err(|error| format!("failed to open Android package installer: {error}"))
}

pub fn shizuku_status<R: Runtime>(app: &AppHandle<R>) -> Result<AndroidShizukuState, String> {
    app.state::<AndroidBackendService<R>>()
        .0
        .run_mobile_plugin("shizukuStatus", ())
        .map_err(|error| format!("failed to read Shizuku status: {error}"))
}

pub fn set_system_bars<R: Runtime>(
    app: &AppHandle<R>,
    background_color: &str,
    dark_icons: bool,
) -> Result<(), String> {
    app.state::<AndroidBackendService<R>>()
        .0
        .run_mobile_plugin::<NativeVoidAck>(
            "setSystemBars",
            SystemBarsRequest {
                background_color,
                dark_icons,
            },
        )
        .map(|_| ())
        .map_err(|error| format!("failed to update Android system bars: {error}"))
}

pub fn open_shizuku<R: Runtime>(app: &AppHandle<R>) -> Result<(), String> {
    app.state::<AndroidBackendService<R>>()
        .0
        .run_mobile_plugin::<NativeVoidAck>("openShizuku", ())
        .map(|_| ())
        .map_err(|error| format!("failed to open Shizuku: {error}"))
}

pub fn request_shizuku_permission<R: Runtime>(app: &AppHandle<R>) -> Result<(), String> {
    app.state::<AndroidBackendService<R>>()
        .0
        .run_mobile_plugin::<NativeVoidAck>("requestShizukuPermission", ())
        .map(|_| ())
        .map_err(|error| format!("failed to request Shizuku permission: {error}"))
}

pub fn shizuku_shell<R: Runtime>(app: &AppHandle<R>, command: &str) -> Result<String, String> {
    app.state::<AndroidBackendService<R>>()
        .0
        .run_mobile_plugin::<ShizukuShellResult>("shizukuShell", ShizukuShellRequest { command })
        .map(|result| result.output)
        .map_err(|error| format!("Shizuku command failed: {error}"))
}

pub fn start_shizuku_display<R: Runtime>(
    app: &AppHandle<R>,
    width: u32,
    height: u32,
    density: u32,
) -> Result<(i32, u16), String> {
    app.state::<AndroidBackendService<R>>()
        .0
        .run_mobile_plugin::<ShizukuDisplayResult>(
            "startShizukuDisplay",
            ShizukuDisplayRequest {
                width,
                height,
                density,
            },
        )
        .map(|result| (result.display_id, result.local_device_port))
        .map_err(|error| format!("failed to create Shizuku virtual display: {error}"))
}

pub fn stop_shizuku_display<R: Runtime>(app: &AppHandle<R>) -> Result<(), String> {
    app.state::<AndroidBackendService<R>>()
        .0
        .run_mobile_plugin::<NativeVoidAck>("stopShizukuDisplay", ())
        .map(|_| ())
        .map_err(|error| format!("failed to stop Shizuku virtual display: {error}"))
}

pub fn launch_package_on_shizuku_display<R: Runtime>(
    app: &AppHandle<R>,
    package_name: &str,
    display_id: i32,
) -> Result<(), String> {
    if display_id <= 0 {
        return Err("Refusing to launch the game on the phone's main display".to_string());
    }
    app.state::<AndroidBackendService<R>>()
        .0
        .run_mobile_plugin::<NativeVoidAck>(
            "launchPackageOnShizukuDisplay",
            ShizukuDisplayLaunchRequest {
                package_name,
                display_id,
            },
        )
        .map(|_| ())
        .map_err(|error| format!("failed to launch game on Shizuku display: {error}"))
}

#[derive(serde::Deserialize)]
struct ProfileFolderSelection {
    uri: Option<String>,
}

#[derive(serde::Serialize)]
struct ProfileFolderRequest<'a> {
    uri: &'a str,
}

#[derive(serde::Deserialize)]
struct ProfileFolderEntries {
    entries: Vec<serde_json::Value>,
}

pub async fn pick_profile_folder<R: Runtime>(app: &AppHandle<R>) -> Result<Option<String>, String> {
    app.state::<AndroidBackendService<R>>()
        .0
        .run_mobile_plugin_async::<ProfileFolderSelection>("pickProfileFolder", ())
        .await
        .map(|selection| selection.uri)
        .map_err(|error| error.to_string())
}

pub fn list_profile_folder<R: Runtime>(
    app: &AppHandle<R>,
    uri: &str,
) -> Result<Vec<serde_json::Value>, String> {
    app.state::<AndroidBackendService<R>>()
        .0
        .run_mobile_plugin::<ProfileFolderEntries>(
            "listProfileFolder",
            ProfileFolderRequest { uri },
        )
        .map(|result| result.entries)
        .map_err(|error| error.to_string())
}
