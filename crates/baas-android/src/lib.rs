//! Android-specific Tauri commands and repository installation.
//! Host builds exercise the updater, APK verification and IPC contracts.

#[cfg(target_os = "android")]
mod backend_service;
#[cfg(target_os = "android")]
mod bootstrap_installer;
#[cfg(any(target_os = "android", test))]
mod client_update;
#[cfg(target_os = "android")]
pub mod commands;
#[cfg(any(target_os = "android", test))]
mod plugin_ack;
#[cfg(any(target_os = "android", test))]
mod update_query;
pub mod updater;

#[cfg(target_os = "android")]
pub use backend_service::share_launch_log;

#[cfg(target_os = "android")]
mod host {
    use std::sync::OnceLock;
    use tauri::{AppHandle, Wry, plugin::TauriPlugin};

    type Logger = fn(&str, &str, String);
    static LOGGER: OnceLock<Logger> = OnceLock::new();

    /// The shell owns the shared pipe registry. None selects WebSocket.
    pub struct ConfigureTransport(pub fn(&AppHandle, Option<String>) -> Result<(), String>);

    pub fn init(logger: Logger) -> TauriPlugin<Wry> {
        LOGGER.get_or_init(|| logger);
        super::backend_service::init()
    }

    pub(crate) fn system_log(level: &str, target: &str, message: impl Into<String>) {
        if let Some(log) = LOGGER.get() {
            log(level, target, message.into());
        }
    }
}

#[cfg(target_os = "android")]
use host::system_log;
#[cfg(target_os = "android")]
pub use host::{ConfigureTransport, init};
