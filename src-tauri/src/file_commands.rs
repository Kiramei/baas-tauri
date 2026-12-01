#[cfg(not(mobile))]
use std::path::{Path, PathBuf};
#[cfg(not(mobile))]
use tauri_plugin_opener::OpenerExt;

/// Opens this installation's configuration or service log directory.
#[tauri::command]
pub fn open_backend_config_folder(app: tauri::AppHandle, logs: Option<bool>) -> Result<(), String> {
    #[cfg(not(mobile))]
    {
        let manager = crate::commands::ensure_default_config(&app)?;
        let folder = backend_config_folder(&manager.config.baas_root(), logs.unwrap_or(false))?;
        app.opener()
            .open_path(folder.to_string_lossy().into_owned(), None::<&str>)
            .map_err(|error| error.to_string())
    }
    #[cfg(mobile)]
    {
        let _ = (app, logs);
        Err("The backend configuration folder is available in the desktop app only".into())
    }
}

#[cfg(not(mobile))]
fn backend_config_folder(root: &Path, logs: bool) -> Result<PathBuf, String> {
    let mut folder = root.join("config");
    if logs {
        folder.push("logs");
    }
    if !folder.is_dir() {
        return Err(format!(
            "The backend folder is not available: {}",
            folder.display()
        ));
    }
    std::path::absolute(folder).map_err(|error| error.to_string())
}

#[cfg(all(test, not(mobile)))]
mod tests {
    use super::backend_config_folder;

    #[test]
    fn resolves_only_the_existing_config_directory_of_the_active_backend() {
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join("config");
        std::fs::create_dir(&folder).unwrap();
        assert_eq!(backend_config_folder(root.path(), false).unwrap(), folder);
        assert!(backend_config_folder(root.path(), true).is_err());
        let logs = folder.join("logs");
        std::fs::create_dir(&logs).unwrap();
        assert_eq!(backend_config_folder(root.path(), true).unwrap(), logs);
    }

    #[test]
    fn missing_config_directory_is_reported_without_creating_files() {
        let root = tempfile::tempdir().unwrap();
        assert!(backend_config_folder(root.path(), false).is_err());
        assert!(!root.path().join("config").exists());
    }
}
