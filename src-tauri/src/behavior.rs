use crate::system_logs::system_log;
#[cfg(not(mobile))]
use baas_i18n::{tray_menu_labels, Language};
#[cfg(not(mobile))]
use std::{
    error::Error,
    sync::{
        atomic::{AtomicBool, Ordering},
        Mutex, OnceLock,
    },
};
#[cfg(not(mobile))]
use tauri::{
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
};
use tauri::{App, AppHandle, Manager, State};

#[cfg(not(mobile))]
#[path = "lightweight.rs"]
pub mod lightweight;

#[cfg(not(mobile))]
#[derive(Default)]
pub struct BehaviorState {
    pub tray_enabled: bool,
    pub minimize_to_tray: AtomicBool,
    lifecycle: Mutex<lightweight::Lifecycle>,
    tray_menu: Mutex<Option<TrayMenuItems>>,
    initial_window_reveal: OnceLock<()>,
}

#[cfg(mobile)]
#[derive(Default)]
pub struct BehaviorState;

#[cfg(not(mobile))]
pub struct TrayMenuItems {
    language: Language,
    show_item: MenuItem<tauri::Wry>,
    hide_item: MenuItem<tauri::Wry>,
    lightweight_item: MenuItem<tauri::Wry>,
    #[cfg(target_os = "macos")]
    menu: Menu<tauri::Wry>,
    quit_item: MenuItem<tauri::Wry>,
}

#[cfg(not(mobile))]
impl BehaviorState {
    /// Handles the with tray menu workflow.
    pub fn with_tray_menu(tray_menu: Option<TrayMenuItems>) -> Self {
        Self {
            tray_enabled: tray_menu.is_some(),
            minimize_to_tray: AtomicBool::new(false),
            lifecycle: Mutex::default(),
            tray_menu: Mutex::new(tray_menu),
            initial_window_reveal: OnceLock::new(),
        }
    }

    fn set_workspace_ready(&self, ready: bool) {
        if let Some(menu) = self.tray_menu.lock().unwrap().as_ref() {
            let _ = menu.lightweight_item.set_enabled(ready);
        }
    }

    // The detached AppKit menu normally needs a window to anchor it.
    #[cfg(target_os = "macos")]
    fn attach_sleep_menu(&self, app: &AppHandle, sleeping: bool) {
        if let Some(tray) = app.tray_by_id("main") {
            let menu = self
                .tray_menu
                .lock()
                .unwrap()
                .as_ref()
                .map(|items| items.menu.clone());
            let _ = tray.set_menu(menu.filter(|_| sleeping));
        }
    }

    /// Performs the set language operation.
    fn set_language(&self, language: Language) -> Result<(), String> {
        let mut guard = self
            .tray_menu
            .lock()
            .map_err(|_| "tray menu state lock poisoned".to_string())?;
        let Some(menu) = guard.as_mut() else {
            return Ok(());
        };
        if menu.language == language {
            return Ok(());
        }

        let labels = tray_menu_labels(language);
        menu.show_item
            .set_text(labels.show_main_window)
            .map_err(|error| error.to_string())?;
        menu.quit_item
            .set_text(labels.exit)
            .map_err(|error| error.to_string())?;
        menu.hide_item
            .set_text(labels.hide_main_window)
            .map_err(|error| error.to_string())?;
        menu.lightweight_item
            .set_text(labels.lightweight_mode)
            .map_err(|error| error.to_string())?;
        menu.language = language;

        Ok(())
    }
}

/// Frontend persists this preference and reapplies it after startup.
#[tauri::command]
pub fn set_minimize_to_tray(
    state: State<'_, BehaviorState>,
    enabled: bool,
    lightweight_delay: Option<u32>,
) -> bool {
    #[cfg(not(mobile))]
    {
        state.minimize_to_tray.store(enabled, Ordering::Relaxed);
        state.lifecycle.lock().unwrap().configure(lightweight_delay);
        state.set_workspace_ready(true);
        state.tray_enabled
    }
    #[cfg(mobile)]
    {
        let _ = (state, enabled, lightweight_delay);
        false
    }
}

#[cfg(not(mobile))]
pub fn handle_main_window_event(window: &tauri::Window, event: &tauri::WindowEvent) {
    if window.label() != "main" {
        return;
    }
    let Some(state) = window.try_state::<BehaviorState>() else {
        return;
    };
    if !state.tray_enabled || !state.minimize_to_tray.load(Ordering::Relaxed) {
        return;
    }
    if matches!(event, tauri::WindowEvent::Resized(_))
        && window.is_minimized().unwrap_or(false)
        && window.hide().is_ok()
    {
        lightweight::hidden(window.app_handle());
    }
    if let tauri::WindowEvent::CloseRequested { api, .. } = event {
        system_log(
            "INFO",
            "window",
            "Main window close requested; hiding to tray",
        );
        // If hiding fails, leave the original close operation available.
        if window.hide().is_ok() {
            api.prevent_close();
            lightweight::hidden(window.app_handle());
        }
    }
}

#[cfg(not(mobile))]
pub fn show_main_window(app: &AppHandle) {
    if !lightweight::show_or_restore(app) {
        return;
    }
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

#[cfg(not(mobile))]
pub fn toggle_main_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        if window.is_visible().unwrap_or(false) && !window.is_minimized().unwrap_or(false) {
            hide_main_window(app);
            return;
        }
    }
    show_main_window(app);
}

#[cfg(not(mobile))]
fn hide_main_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        if window.hide().is_ok() {
            lightweight::hidden(app);
        }
    }
}

/// Reveals the desktop window on first startup, preserving its state across WebView reloads.
#[tauri::command]
pub async fn splash_off(app: AppHandle) {
    system_log("DEBUG", "window", "Splash close requested");
    if let Some(main) = app.get_webview_window("main") {
        let show = || {
            let _ = main.show();
            let _ = main.set_focus();
        };
        #[cfg(not(mobile))]
        show_on_first_bootstrap(&app.state::<BehaviorState>().initial_window_reveal, show);
        #[cfg(mobile)]
        show();
    } else {
        eprintln!("⚠️ main window not found when calling splash_off()");
    }
}

#[cfg(not(mobile))]
fn show_on_first_bootstrap(initial_window_reveal: &OnceLock<()>, show: impl FnOnce()) {
    initial_window_reveal.get_or_init(show);
}

/// Performs the set backend locale operation.
#[cfg(not(mobile))]
#[tauri::command]
pub fn set_backend_locale(state: State<'_, BehaviorState>, lang: String) -> Result<(), String> {
    system_log(
        "INFO",
        "locale",
        format!("Backend locale change requested lang={lang}"),
    );
    state.set_language(Language::parse(&lang))
}

/// Performs the set backend locale operation.
#[cfg(mobile)]
#[tauri::command]
pub fn set_backend_locale(_state: State<'_, BehaviorState>, _lang: String) -> Result<(), String> {
    system_log(
        "DEBUG",
        "locale",
        "Backend locale command ignored on mobile",
    );
    Ok(())
}

/// Handles the inject tray icon workflow.
#[cfg(not(mobile))]
pub fn inject_tray_icon(app: &mut App) -> Result<TrayMenuItems, Box<dyn Error>> {
    let language = Language::default();
    let labels = tray_menu_labels(language);
    let show_i = MenuItem::with_id(app, "show", labels.show_main_window, true, None::<&str>)?;
    let quit_i = MenuItem::with_id(app, "quit", labels.exit, true, None::<&str>)?;
    let hide_i = MenuItem::with_id(app, "hide", labels.hide_main_window, true, None::<&str>)?;
    let lightweight_i = MenuItem::with_id(
        app,
        "lightweight",
        labels.lightweight_mode,
        false,
        None::<&str>,
    )?;
    let menu = Menu::with_items(app, &[&show_i, &hide_i, &lightweight_i, &quit_i])?;

    #[cfg(target_os = "macos")]
    let tray_icon = tauri::image::Image::new(include_bytes!("../icons/tray-macos.rgba"), 44, 44);
    #[cfg(not(target_os = "macos"))]
    let tray_icon = app
        .default_window_icon()
        .ok_or("Missing application tray icon")?
        .clone();

    let tray = TrayIconBuilder::with_id("main")
        .icon(tray_icon)
        .icon_as_template(cfg!(target_os = "macos"))
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "show" => {
                show_main_window(app);
            }
            "quit" => {
                app.exit(0);
            }
            "hide" => hide_main_window(app),
            "lightweight" => lightweight::request(app),
            _ => {}
        });
    #[cfg(not(target_os = "macos"))]
    let tray = tray.menu(&menu);
    #[cfg(target_os = "macos")]
    let sleep_menu = menu.clone();

    tray.on_tray_icon_event(move |tray, event| match event {
        TrayIconEvent::Click {
            button: MouseButton::Left,
            button_state: MouseButtonState::Up,
            ..
        } => toggle_main_window(tray.app_handle()),
        #[cfg(target_os = "macos")]
        TrayIconEvent::Click {
            button: MouseButton::Right,
            button_state: MouseButtonState::Up,
            rect,
            ..
        } => {
            let tray = tray.clone();
            let menu = menu.clone();
            // AppKit tracks the menu in a nested event loop. Leave Tauri's tray callback first.
            dispatch2::DispatchQueue::main().exec_async(move || {
                let app = tray.app_handle();
                let Some(window) = app.get_webview_window("main") else {
                    return;
                };
                // Anchor below the status item and keep the menu detached from it.
                let result = app.cursor_position().and_then(|cursor| {
                    let window_scale = window.scale_factor()?;
                    // Tao reports the cursor in primary-display pixels; the tray and window
                    // bounds use their own display scales.
                    let primary_scale = app
                        .primary_monitor()?
                        .map_or(window_scale, |monitor| monitor.scale_factor());
                    let cursor = cursor.to_logical::<f64>(primary_scale);
                    let tray_scale = app
                        .monitor_from_point(cursor.x, cursor.y)?
                        .map_or(primary_scale, |monitor| monitor.scale_factor());
                    let tray_origin = rect.position.to_logical::<f64>(tray_scale);
                    let tray_size = rect.size.to_logical::<f64>(tray_scale);
                    let window_origin = window.inner_position()?.to_logical::<f64>(window_scale);
                    let position = tauri::LogicalPosition::new(
                        tray_origin.x - window_origin.x,
                        tray_origin.y + tray_size.height - window_origin.y,
                    );
                    window.popup_menu_at(&menu, position)
                });
                // tray-icon highlights the native button on right-down. The detached menu
                // does not reset that state on dismissal.
                let reset_highlight = tray.with_inner_tray_icon(|icon| {
                    let Some(main_thread) = objc2::MainThreadMarker::new() else {
                        return;
                    };
                    if let Some(button) = icon
                        .ns_status_item()
                        .and_then(|item| item.button(main_thread))
                    {
                        button.highlight(false);
                    }
                });
                if let Err(error) = result.and(reset_highlight) {
                    system_log("WARN", "tray", format!("Unable to show tray menu: {error}"));
                }
            });
        }
        _ => {}
    })
    .build(app)?;
    Ok(TrayMenuItems {
        language,
        show_item: show_i,
        hide_item: hide_i,
        lightweight_item: lightweight_i,
        #[cfg(target_os = "macos")]
        menu: sleep_menu,
        quit_item: quit_i,
    })
}

/// Handles the disable f5 press event workflow.
pub fn disable_f5_press_event(app: &impl Manager<tauri::Wry>) {
    let _win = app
        .get_webview_window("main")
        .expect("window 'main' not found");

    // Disable F5 Refresh
    #[cfg(not(debug_assertions))]
    {
        let harden_js = r#"
                  (function () {
                    addEventListener('keydown', function (e) {
                      const key = e.key && e.key.toLowerCase();
                      const isReload = (e.key === 'F5') ||
                                       (e.ctrlKey && key === 'r') ||
                                       (e.metaKey && key === 'r');
                      if (isReload) {
                        e.preventDefault();
                        e.stopImmediatePropagation();
                        e.stopPropagation();
                        console.log('[prod] reload blocked');
                      }
                    }, { capture: true });

                    addEventListener('beforeunload', function (e) {
                      if (window.__BAAS_ALLOW_RELOAD__) {
                        return;
                      }
                      e.preventDefault();
                      e.returnValue = '';
                    }, { capture: true });
                  })();
                "#;
        _win.eval(harden_js).ok();
    }
}

#[cfg(all(test, not(mobile)))]
mod tests {
    use super::*;

    #[test]
    fn reload_in_the_background_does_not_reveal_the_main_window() {
        let launch = OnceLock::new();
        let mut visible = false;
        show_on_first_bootstrap(&launch, || visible = true);
        assert!(visible);

        visible = false;
        show_on_first_bootstrap(&launch, || visible = true);
        assert!(!visible);
    }
}
