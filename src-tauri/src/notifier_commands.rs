use crate::system_logs::system_log;
use baas_notifier::NotifyPayload;
use tauri::{AppHandle, Runtime};

/// Bridges frontend script lifecycle events to the shared native notification crate.
#[tauri::command]
pub fn baas_notify<R: Runtime>(app: AppHandle<R>, payload: NotifyPayload) -> Result<(), String> {
    system_log("DEBUG", "notification", "System notification requested");
    baas_notifier::show_notification(&app, payload).map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    const DESKTOP_CAPABILITY: &str = include_str!("../capabilities/default.json");
    const ANDROID_CAPABILITY: &str = include_str!("../capabilities/android.json");

    fn permission_strings(capability_json: &str) -> Vec<String> {
        let capability: Value =
            serde_json::from_str(capability_json).expect("valid Tauri capability JSON");
        capability["permissions"]
            .as_array()
            .expect("capability permissions array")
            .iter()
            .filter_map(|entry| entry.as_str().map(str::to_owned))
            .collect()
    }

    #[test]
    fn desktop_and_android_capabilities_grant_notification_default() {
        let desktop: Value =
            serde_json::from_str(DESKTOP_CAPABILITY).expect("valid desktop capability JSON");
        let platforms: Vec<&str> = desktop["platforms"]
            .as_array()
            .expect("desktop capability platforms array")
            .iter()
            .filter_map(Value::as_str)
            .collect();
        for platform in ["windows", "macOS", "linux"] {
            assert!(
                platforms.contains(&platform),
                "desktop capability must cover {platform}"
            );
        }

        assert!(
            permission_strings(DESKTOP_CAPABILITY)
                .iter()
                .any(|permission| permission == "notification:default"),
            "desktop capability must grant notification:default for tauri-plugin-notification's webview init script"
        );
        assert!(
            permission_strings(ANDROID_CAPABILITY)
                .iter()
                .any(|permission| permission == "notification:default"),
            "android capability must continue granting notification:default"
        );
    }
}
