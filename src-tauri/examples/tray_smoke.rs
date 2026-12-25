//! Isolated native smoke: production tray/window handlers, no singleton plugin or BAAS backend.
//! Run manually on a desktop: cargo run -p baas-tauri --example tray_smoke
//! Pass `-- --close-only` to check close events independently of native minimize events.
#![allow(dead_code)]
#[path = "../src/behavior.rs"]
mod behavior;
#[cfg(not(mobile))]
mod platform {
    pub fn prepare_main_window(_app: &tauri::AppHandle) {}
}
mod system_logs {
    pub fn system_log(_level: &str, _scope: &str, message: impl AsRef<str>) {
        println!("{}", message.as_ref());
    }
}

/// AppKit reports `NSWindow.isVisible() == false` while a window is miniaturized
/// in the Dock, unlike Windows/Linux where a minimized window stays visible.
fn is_normal_minimize_state(is_macos: bool, visible: bool, minimized: bool) -> bool {
    if is_macos {
        !visible && minimized
    } else {
        visible && minimized
    }
}

#[cfg(not(mobile))]
fn main() {
    use std::{
        cell::Cell,
        rc::Rc,
        time::{Duration, Instant},
    };
    use tauri::{Manager, RunEvent, WebviewUrl, WebviewWindow, WebviewWindowBuilder};
    // Bounded event pumping is intentional in this synchronous native smoke test.
    #[allow(deprecated)]
    fn pump(app: &mut tauri::App) -> bool {
        let exit_requested = Rc::new(Cell::new(false));
        let start = Instant::now();
        while !exit_requested.get() && start.elapsed() < Duration::from_millis(500) {
            let exit_requested = Rc::clone(&exit_requested);
            app.run_iteration(move |handle, event| {
                if let RunEvent::ExitRequested { api, code, .. } = event {
                    if code.is_none() && behavior::lightweight::keep_alive(handle, |_| {}) {
                        api.prevent_exit();
                    } else {
                        exit_requested.set(true);
                    }
                }
            });
            std::thread::sleep(Duration::from_millis(10));
        }
        exit_requested.get()
    }
    fn close_and_expect_exit(app: &mut tauri::App, window: &WebviewWindow) {
        window.close().unwrap();
        assert!(pump(app), "closing the last window must request app exit");
        assert!(app.get_webview_window("main").is_none());
        app.cleanup_before_exit();
    }
    fn keeps_normal_minimize(window: &WebviewWindow) -> bool {
        is_normal_minimize_state(
            cfg!(target_os = "macos"),
            window.is_visible().unwrap(),
            window.is_minimized().unwrap(),
        )
    }
    let args: Vec<_> = std::env::args().collect();
    let no_tray = args.iter().any(|arg| arg == "--no-tray");
    let close_only = args.iter().any(|arg| arg == "--close-only");
    let data_dir = tempfile::tempdir().expect("isolated WebView data");
    let mut context = tauri::generate_context!();
    context.config_mut().identifier = "org.baas.tray-smoke".into();
    let config = &mut context.config_mut().app.windows[0];
    config.create = false;
    config.url = WebviewUrl::External("about:blank".parse().unwrap());
    config.data_directory = Some(data_dir.path().to_path_buf());
    config.title = "BAAS isolated tray smoke".into();
    let mut app = tauri::Builder::default()
        .setup(move |app| {
            let menu = if no_tray {
                None
            } else {
                Some(behavior::inject_tray_icon(app)?)
            };
            app.manage(behavior::BehaviorState::with_tray_menu(menu));
            Ok(())
        })
        .on_window_event(behavior::handle_main_window_event)
        .build(context)
        .expect("native test app");
    let window = WebviewWindowBuilder::new(
        &app,
        "main",
        WebviewUrl::External("about:blank".parse().unwrap()),
    )
    .title("BAAS isolated tray smoke")
    .data_directory(data_dir.path().to_path_buf())
    .inner_size(420.0, 240.0)
    .build()
    .expect("native window");
    pump(&mut app);
    if no_tray {
        assert!(!behavior::set_minimize_to_tray(app.state(), true, Some(0)));
        assert!(!behavior::lightweight::enter_lightweight_mode(window.clone(), None).unwrap());
        if !close_only {
            window.minimize().unwrap();
            pump(&mut app);
            assert!(
                keeps_normal_minimize(&window),
                "missing tray must not hide window"
            );
            behavior::show_main_window(app.handle());
            pump(&mut app);
        }
        close_and_expect_exit(&mut app, &window);
        println!("PASS: closing with no tray requests exit");
        return;
    }
    assert!(behavior::set_minimize_to_tray(app.state(), true, None));
    if !close_only {
        window.minimize().unwrap();
        pump(&mut app);
        assert!(
            !window.is_visible().unwrap(),
            "enabled minimize must hide to tray"
        );
        behavior::show_main_window(app.handle());
        pump(&mut app);
        assert!(
            window.is_visible().unwrap() && !window.is_minimized().unwrap(),
            "tray restore"
        );
        behavior::toggle_main_window(app.handle());
        pump(&mut app);
        assert!(
            !window.is_visible().unwrap(),
            "tray click hides visible window"
        );
        behavior::toggle_main_window(app.handle());
        pump(&mut app);
        assert!(
            window.is_visible().unwrap(),
            "tray click restores hidden window"
        );
    }
    window.close().unwrap();
    assert!(!pump(&mut app), "close to tray keeps the app running");
    assert!(
        !window.is_visible().unwrap(),
        "enabled preference hides the window on close"
    );
    behavior::show_main_window(app.handle());
    pump(&mut app);
    assert!(window.is_visible().unwrap(), "tray restore after close");
    assert!(behavior::lightweight::enter_lightweight_mode(window, None).unwrap());
    assert!(!pump(&mut app), "releasing the WebView must not exit");
    assert!(app.get_webview_window("main").is_none());
    behavior::toggle_main_window(app.handle());
    behavior::show_main_window(app.handle());
    let start = Instant::now();
    let window = loop {
        assert!(!pump(&mut app));
        if let Some(window) = app
            .get_webview_window("main")
            .filter(|w| w.is_visible().unwrap())
        {
            break window;
        }
        assert!(
            start.elapsed() < Duration::from_secs(15),
            "restore timed out"
        );
    };
    assert_eq!(app.webview_windows().len(), 1);
    assert!(behavior::lightweight::lightweight_resume(app.state()));
    assert!(!behavior::lightweight::lightweight_resume(app.state()));
    println!("PASS: WebView released, rebuilt once and marked for resume");
    behavior::set_minimize_to_tray(app.state(), false, None);
    if !close_only {
        window.minimize().unwrap();
        pump(&mut app);
        assert!(
            keeps_normal_minimize(&window),
            "disabled preference keeps normal minimize"
        );
        behavior::show_main_window(app.handle());
        pump(&mut app);
    }
    close_and_expect_exit(&mut app, &window);
    println!("PASS: closing hides to tray when enabled and requests exit when disabled");
}

#[cfg(mobile)]
fn main() {}

#[cfg(test)]
mod tests {
    use super::is_normal_minimize_state;

    #[test]
    fn normal_minimize_matches_platform_visibility_semantics() {
        assert!(is_normal_minimize_state(true, false, true));
        assert!(!is_normal_minimize_state(true, false, false));
        assert!(!is_normal_minimize_state(true, true, false));
        assert!(!is_normal_minimize_state(true, true, true));

        assert!(is_normal_minimize_state(false, true, true));
        assert!(!is_normal_minimize_state(false, false, true));
        assert!(!is_normal_minimize_state(false, false, false));
        assert!(!is_normal_minimize_state(false, true, false));
    }
}
