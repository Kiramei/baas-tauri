//! Release the desktop WebView without ending the managed backend's lifetime.
use super::{system_log, BehaviorState};
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, WebviewWindowBuilder};

#[derive(Default, PartialEq, Debug)]
enum Phase {
    #[default]
    Open,
    Releasing {
        reopen: bool,
    },
    Sleeping,
    Restoring,
}

#[derive(Default)]
pub(super) struct Lifecycle {
    phase: Phase,
    generation: u64,
    delay_minutes: Option<u32>,
    timer: Option<tauri::async_runtime::JoinHandle<()>>,
    resume: bool,
    bounds: Option<(PhysicalPosition<i32>, PhysicalSize<u32>)>,
    maximized: bool,
}

impl Lifecycle {
    fn cancel_timer(&mut self) {
        if let Some(timer) = self.timer.take() {
            timer.abort();
        }
        self.generation += 1;
    }

    pub(super) fn configure(&mut self, delay: Option<u32>) {
        self.cancel_timer();
        self.delay_minutes = delay;
    }

    fn begin_release(&mut self, generation: Option<u64>) -> bool {
        if self.phase != Phase::Open || generation.is_some_and(|id| id != self.generation) {
            return false;
        }
        self.cancel_timer();
        self.phase = Phase::Releasing { reopen: false };
        true
    }

    fn finish_release(&mut self) -> Option<bool> {
        let Phase::Releasing { reopen } = self.phase else {
            return None;
        };
        self.phase = Phase::Sleeping;
        Some(reopen)
    }

    // A show request can arrive between destroy() and the last-window exit event.
    fn show(&mut self) -> bool {
        self.cancel_timer();
        match &mut self.phase {
            Phase::Open => true,
            Phase::Releasing { reopen } => {
                *reopen = true;
                false
            }
            Phase::Sleeping => {
                self.phase = Phase::Restoring;
                self.resume = true;
                false
            }
            Phase::Restoring => false,
        }
    }
}

pub(super) fn hidden(app: &AppHandle) {
    let state = app.state::<BehaviorState>();
    let mut lifecycle = state.lifecycle.lock().unwrap();
    let Some(delay) = lifecycle.delay_minutes else {
        return;
    };
    lifecycle.cancel_timer();
    let generation = lifecycle.generation;
    let app = app.clone();
    lifecycle.timer = Some(tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_secs(u64::from(delay) * 60)).await;
        let state = app.state::<BehaviorState>();
        let current = state.lifecycle.lock().unwrap().generation;
        if current == generation
            && app
                .get_webview_window("main")
                .is_some_and(|w| matches!(w.is_visible(), Ok(false)))
        {
            let _ = app.emit_to("main", "desktop://lightweight", generation);
        }
    }));
}

pub(super) fn request(app: &AppHandle) {
    let state = app.state::<BehaviorState>();
    let generation = state.lifecycle.lock().unwrap().generation;
    // The workspace listener saves preferences and declines requests during updates.
    let _ = app.emit_to("main", "desktop://lightweight", generation);
}

#[tauri::command]
pub fn enter_lightweight_mode(
    window: tauri::WebviewWindow,
    generation: Option<u64>,
) -> Result<bool, String> {
    let state = window.state::<BehaviorState>();
    if window.label() != "main" || !state.tray_enabled {
        return Ok(false);
    }
    let maximized = window.is_maximized().unwrap_or(false);
    let bounds = if !maximized && !window.is_minimized().unwrap_or(true) {
        window.outer_position().ok().zip(window.inner_size().ok())
    } else {
        None
    };
    {
        let mut lifecycle = state.lifecycle.lock().unwrap();
        if !lifecycle.begin_release(generation) {
            return Ok(false);
        }
        lifecycle.maximized = maximized;
        lifecycle.bounds = bounds;
    }
    if let Err(error) = window.destroy() {
        state.lifecycle.lock().unwrap().phase = Phase::Open;
        return Err(error.to_string());
    }
    Ok(true)
}

/// Consume only the implicit last-window exit following our own destroy().
pub fn keep_alive(app: &AppHandle, detach: impl FnOnce(&AppHandle)) -> bool {
    let state = app.state::<BehaviorState>();
    let reopen = state.lifecycle.lock().unwrap().finish_release();
    let Some(reopen) = reopen else { return false };
    detach(app);
    state.set_workspace_ready(false);
    #[cfg(target_os = "macos")]
    state.attach_sleep_menu(app, true);
    system_log(
        "INFO",
        "window",
        "Lightweight mode entered; main WebView released",
    );
    if reopen {
        super::show_main_window(app);
    }
    true
}

/// Called once by SetupPage before any installer or backend restart command.
#[tauri::command]
pub fn lightweight_resume(state: tauri::State<'_, BehaviorState>) -> bool {
    let mut lifecycle = state.lifecycle.lock().unwrap();
    lifecycle.configure(None);
    std::mem::take(&mut lifecycle.resume)
}

/// Returns true when the caller should show the existing window.
pub(super) fn show_or_restore(app: &AppHandle) -> bool {
    let Some(state) = app.try_state::<BehaviorState>() else {
        return true;
    };
    let (bounds, maximized) = {
        let mut lifecycle = state.lifecycle.lock().unwrap();
        let sleeping = lifecycle.phase == Phase::Sleeping;
        let show = lifecycle.show();
        if !sleeping {
            return show;
        }
        (lifecycle.bounds, lifecycle.maximized)
    };

    // Building WebView2 on the Windows event thread can deadlock.
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let result = app
            .config()
            .app
            .windows
            .iter()
            .find(|config| config.label == "main")
            .ok_or_else(|| "Missing main window configuration".to_string())
            .and_then(|config| {
                WebviewWindowBuilder::from_config(&app, config)
                    .and_then(|builder| builder.visible(false).build())
                    .map_err(|error| error.to_string())
            });
        let state = app.state::<BehaviorState>();
        match result {
            Ok(window) => {
                if let Some((position, size)) = bounds {
                    let _ = window.set_size(size);
                    let _ = window.set_position(position);
                }
                if maximized {
                    let _ = window.maximize();
                }
                crate::platform::prepare_main_window(&app);
                #[cfg(target_os = "macos")]
                state.attach_sleep_menu(&app, false);
                state.lifecycle.lock().unwrap().phase = Phase::Open;
                let _ = window.show();
                let _ = window.set_focus();
                system_log(
                    "INFO",
                    "window",
                    "Restored main WebView from lightweight mode",
                );
            }
            Err(error) => {
                state.lifecycle.lock().unwrap().phase = Phase::Sleeping;
                system_log(
                    "ERROR",
                    "window",
                    format!("Cannot restore main WebView: {error}"),
                );
            }
        }
    });
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn restoring_or_changing_preferences_invalidates_a_pending_release() {
        let mut state = Lifecycle::default();
        state.configure(Some(1));
        let generation = state.generation;
        assert!(state.show());
        assert!(!state.begin_release(Some(generation)));
        let generation = state.generation;
        state.configure(None);
        assert!(!state.begin_release(Some(generation)));
        assert!(state.finish_release().is_none());
    }

    #[test]
    fn only_one_exit_is_suppressed_and_rapid_reopen_is_coalesced() {
        let mut state = Lifecycle::default();
        assert!(state.begin_release(None));
        assert!(!state.begin_release(None));
        assert!(!state.show());
        assert_eq!(state.finish_release(), Some(true));
        assert_eq!(state.finish_release(), None);
        assert!(!state.show());
        assert_eq!(state.phase, Phase::Restoring);
        assert!(!state.show());
        assert!(state.resume);
        assert!(!state.begin_release(None));
    }
}
