use crate::{
    behavior::{self, disable_f5_press_event, inject_tray_icon, BehaviorState},
    commands::{ensure_default_config, BackendProcessManager},
    native_window_controls,
    pipe_commands::BackendPipeManager,
    shm_commands::BackendShmManager,
    system_logs::{initialize_system_logs, system_log},
};
#[cfg(windows)]
#[path = "windows/window_material.rs"]
pub(crate) mod window_material;
use baas_shortcut::{apply_shortcut_bindings, install_global_shortcut_plugin, ShortcutRegistry};
use baas_updater::app::UpdaterTermManager;
use tauri::{Builder, Manager, RunEvent, Wry};

pub(crate) fn prepare_main_window(app: &tauri::AppHandle) {
    native_window_controls::initialize(app);
    #[cfg(windows)]
    window_material::initialize(app);
    disable_f5_press_event(app);
}

fn detach_main_window(app: &tauri::AppHandle) {
    app.state::<BackendPipeManager>().detach_webview();
    app.state::<BackendShmManager>().detach_webview();
    // The profile shortcuts dispatch to the WebView. Don't reserve them while it is gone.
    let _ = apply_shortcut_bindings(app.clone(), &app.state::<ShortcutRegistry>(), Vec::new());
}

pub(crate) fn run(builder: Builder<Wry>) {
    let context = tauri::generate_context!();
    #[cfg(windows)]
    let (builder, context) = {
        let mut context = context;
        // New windows start without an effect. Apply the configured material once
        // in prepare_main_window, including after lightweight mode recreates it.
        let effects = context
            .config_mut()
            .app
            .windows
            .iter_mut()
            .find(|window| window.label == "main")
            .and_then(|window| {
                // Win10 Acrylic paints the invisible resize margins of a shadowed
                // frameless window. Choose one frame before creation so toggling
                // the material never changes the window's size.
                let os = windows_version::OsVersion::current();
                if os.major == 10
                    && os.build < 22000
                    && !window.decorations
                    && !windows_version::is_server()
                {
                    window.shadow = false;
                }
                window.window_effects.take()
            });
        (builder.manage(window_material::Acrylic(effects)), context)
    };
    let app = builder
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            system_log(
                "INFO",
                "single_instance",
                "Existing application instance activated",
            );
            behavior::show_main_window(app);
        }))
        .plugin(tauri_plugin_updater::Builder::new().build())
        .setup(|app| {
            let log_state = initialize_system_logs(app.handle()).map_err(std::io::Error::other)?;
            app.manage(log_state);
            system_log("INFO", "lifecycle", "Desktop setup started");
            prepare_main_window(app.handle());
            app.manage(ShortcutRegistry::default());
            install_global_shortcut_plugin(app.handle()).map_err(std::io::Error::other)?;

            // Add tray icon to the app
            let tray_menu = inject_tray_icon(app).ok();
            app.manage(BehaviorState::with_tray_menu(tray_menu));

            let config_manager =
                ensure_default_config(app.handle()).map_err(std::io::Error::other)?;
            app.manage(BackendPipeManager::default());
            app.manage(BackendShmManager::default());
            app.manage(UpdaterTermManager::default());
            let backend = BackendProcessManager::default();
            let _ = backend.stop_for_config(&config_manager.config);
            let _ = backend.remember_config(&config_manager.config);
            app.manage(backend);
            system_log("INFO", "lifecycle", "Desktop setup completed");
            Ok(())
        })
        .on_window_event(behavior::handle_main_window_event)
        .build(context)
        .expect("error while building tauri application");

    app.run(|app, event| match event {
        #[cfg(target_os = "macos")]
        RunEvent::Reopen { .. } => behavior::show_main_window(app),
        RunEvent::ExitRequested {
            code: None, api, ..
        } if behavior::lightweight::keep_alive(app, detach_main_window) => {
            api.prevent_exit();
        }
        RunEvent::ExitRequested { .. } | RunEvent::Exit => {
            system_log(
                "INFO",
                "lifecycle",
                "Tauri exit requested; stopping managed processes",
            );
            let backend = app.state::<BackendProcessManager>();
            backend.begin_shutdown();
            let updater = app.state::<UpdaterTermManager>();
            let _ = updater.abort(Default::default());
            let _ = backend.stop_all();
            let pipe = app.state::<BackendPipeManager>();
            let _ = pipe.close_all();
            let shm = app.state::<BackendShmManager>();
            let _ = shm.close_all();
        }
        _ => {}
    });
}
