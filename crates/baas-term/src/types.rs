//! Shared data structures for terminal sessions, task state, and renderer
//! events.

use portable_pty::{Child, MasterPty};
use serde::Serialize;
use std::{
    collections::HashMap,
    sync::{Arc, Mutex, atomic::AtomicBool, mpsc::Sender},
};

/// Mutable state shared by the terminal manager and worker tasks.
///
/// This type is public for lower-level integrations that need to build custom
/// task orchestration.
#[derive(Default)]
pub struct TermState {
    /// The id for the currently active session, if any.
    pub current_session_id: Option<String>,
    /// Handles for process and thread tasks currently owned by the session.
    pub tasks: HashMap<String, Arc<TaskHandle>>,
    /// Channel used to send renderer events for the active session.
    pub renderer_tx: Option<Sender<RendererEvent>>,
    /// Last planned workflow graph for the active session.
    pub workflow_plan: Option<WorkflowPlan>,
    /// Full output for the active setup session.
    #[cfg(feature = "desktop")]
    pub transcript: Option<Arc<Mutex<crate::renderer::TerminalTranscript>>>,
    /// Terminal rows used for new and resized PTYs.
    pub rows: u16,
    /// Terminal columns used for new and resized PTYs.
    pub cols: u16,
}

#[cfg(feature = "desktop")]
impl TermState {
    pub fn transcript_after(&self, revision: u64) -> Option<crate::renderer::TranscriptSnapshot> {
        self.transcript
            .as_ref()?
            .lock()
            .ok()?
            .snapshot_after(revision)
    }

    pub fn finish_capture(&mut self, session_id: &str) {
        if self.current_session_id.as_deref() == Some(session_id) {
            self.transcript = None;
            if let Some(tx) = self.renderer_tx.take() {
                let _ = tx.send(RendererEvent::Shutdown);
            }
        }
    }
}

/// Completion notification sent by worker tasks.
#[derive(Clone)]
pub struct TaskCompletion {
    /// Stable task identifier.
    pub task_id: String,
    /// Whether the task completed successfully.
    pub success: bool,
}

/// Runtime handle for a spawned task.
pub enum TaskHandle {
    /// Child process plus its master PTY when it has one.
    Process {
        /// Child process handle.
        child: Arc<Mutex<Box<dyn Child + Send>>>,
        /// Master PTY used for resize operations.
        master: Option<Arc<Mutex<Box<dyn MasterPty + Send>>>>,
    },
    /// In-process worker thread controlled by a cancellation token.
    Thread {
        /// Cancellation flag observed by cooperative thread tasks.
        cancel: Arc<AtomicBool>,
    },
}

/// One process command executed inside a [`TaskSpec`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskCommandSpec {
    /// Display command shown to the UI.
    pub command: String,
    /// Program executable for process tasks.
    pub program: String,
    /// Program arguments for process tasks.
    pub args: Vec<String>,
    /// Program run directory.
    pub cwd: String,
    /// Program run env var.
    pub env: Vec<(String, String)>,
    /// Whether this command should be spawned and detached instead of waited on.
    pub detached: bool,
    /// Optional pid file written when a detached command starts.
    pub detached_pid_file: Option<String>,
}

/// Metadata used to start and render a task.
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskSpec {
    /// Stable task identifier.
    pub task_id: String,
    /// Renderer region that receives the task output.
    pub region_id: String,
    /// 1-based step number displayed in the task title.
    pub step_index: u8,
    /// Total number of steps displayed in the task title.
    pub step_total: u8,
    /// Human-readable task name.
    pub name: String,
    /// Display command shown to the UI.
    pub command: String,
    /// Program executable for process tasks.
    pub program: String,
    /// Program arguments for process tasks.
    pub args: Vec<String>,
    /// Program run directory.
    pub cwd: String,
    /// Program run env var
    pub env: Vec<(String, String)>,
    /// Whether the primary command should be spawned and detached instead of waited on.
    pub detached: bool,
    /// Optional pid file written when the primary detached command starts.
    pub detached_pid_file: Option<String>,
    /// Additional process commands executed serially in this same task region.
    pub after: Vec<TaskCommandSpec>,
    /// Optional maximum number of recent output lines shown while this task is running.
    pub running_region_max_lines: Option<usize>,
    /// Whether running output should be rendered without per-region line clipping.
    pub running_region_unlimited: bool,
}

impl TaskSpec {
    /// Appends a process command to run after the primary command.
    ///
    /// The appended command shares this task's renderer region and final status.
    /// If any command exits unsuccessfully, later commands are not executed.
    pub fn after(mut self, command: impl Into<TaskCommandSpec>) -> Self {
        self.after.push(command.into());
        self
    }

    /// Returns the primary command followed by appended commands.
    pub fn process_commands(&self) -> Vec<TaskCommandSpec> {
        let mut commands = vec![TaskCommandSpec {
            command: self.command.clone(),
            program: self.program.clone(),
            args: self.args.clone(),
            cwd: self.cwd.clone(),
            env: self.env.clone(),
            detached: self.detached,
            detached_pid_file: self.detached_pid_file.clone(),
        }];
        commands.extend(self.after.clone());
        commands
    }

    /// Sets the maximum number of recent output lines shown while this task is running.
    pub fn with_running_region_max_lines(mut self, max_lines: usize) -> Self {
        self.running_region_max_lines = Some(max_lines.max(1));
        self.running_region_unlimited = false;
        self
    }

    /// Disables per-region line clipping while this task is running.
    pub fn without_running_region_limit(mut self) -> Self {
        self.running_region_max_lines = None;
        self.running_region_unlimited = true;
        self
    }
}

/// A workflow task node rendered by the frontend graph.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowNode {
    /// Stable task identifier.
    pub task_id: String,
    /// Renderer region receiving task output.
    pub region_id: String,
    /// 1-based task index calculated by the workflow builder.
    pub step_index: u8,
    /// Total task count calculated by the workflow builder.
    pub step_total: u8,
    /// Zero-based stage used by graph layout.
    pub stage: u8,
    /// Zero-based row inside a parallel stage.
    pub lane: u8,
    /// Human-readable task name.
    pub name: String,
    /// Short task description shown in graph tooltips.
    pub description: String,
    /// Display command or action text.
    pub command: String,
    /// Optional maximum number of recent output lines shown while this task is running.
    pub running_region_max_lines: Option<usize>,
    /// Whether running output should be rendered without per-region line clipping.
    pub running_region_unlimited: bool,
}

/// A directed edge between workflow task nodes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowEdge {
    /// Source task id.
    pub from: String,
    /// Target task id.
    pub to: String,
}

/// Complete workflow graph emitted before task execution starts.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowPlan {
    /// Ordered task graph nodes.
    pub nodes: Vec<WorkflowNode>,
    /// Directed dependency edges.
    pub edges: Vec<WorkflowEdge>,
}

impl WorkflowPlan {
    /// Returns the graph node for a task id.
    pub fn node(&self, task_id: &str) -> Option<&WorkflowNode> {
        self.nodes.iter().find(|node| node.task_id == task_id)
    }

    /// Applies calculated workflow numbering to a task spec.
    pub fn apply_to_spec(&self, spec: &mut TaskSpec) {
        if let Some(node) = self.node(&spec.task_id) {
            spec.step_index = node.step_index;
            spec.step_total = node.step_total;
        }
    }
}

/// Metadata returned when a terminal session starts.
///
/// Serialized fields use camelCase for Tauri event payload compatibility.
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionMetadata {
    /// Unique session id.
    pub session_id: String,
    /// Session status, typically `"running"`.
    pub status: String,
}

/// Payload emitted when a session starts.
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionStartedPayload {
    /// Unique session id.
    pub session_id: String,
    /// Session status, typically `"running"`.
    pub status: String,
}

/// Payload containing a rendered terminal-dashboard chunk.
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DashboardLogPayload {
    /// Unique session id.
    pub session_id: String,
    /// Terminal text or control sequence chunk to append.
    pub chunk: String,
}

/// Payload emitted when a terminal region has stopped repainting.
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StableRegionPayload {
    /// Unique session id.
    pub session_id: String,
    /// Stable task identifier.
    pub task_id: String,
    /// Renderer region that stopped repainting.
    pub region_id: String,
    /// Final region title shown in the terminal dashboard.
    pub title: String,
    /// Final region lines without running-view clipping.
    pub lines: Vec<String>,
}

/// Payload emitted when a task starts.
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskStartedPayload {
    /// Unique session id.
    pub session_id: String,
    /// Stable task identifier.
    pub task_id: String,
    /// Renderer region for the task output.
    pub region_id: String,
    /// 1-based step number.
    pub step_index: u8,
    /// Total number of steps in the session flow.
    pub step_total: u8,
    /// Human-readable task name.
    pub name: String,
    /// Display command shown to the UI.
    pub command: String,
    /// Task status, typically `"running"`.
    pub status: String,
}

/// Payload emitted when the full workflow graph is known.
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowPlannedPayload {
    /// Unique session id.
    pub session_id: String,
    /// Ordered task graph nodes.
    pub nodes: Vec<WorkflowNode>,
    /// Directed dependency edges.
    pub edges: Vec<WorkflowEdge>,
}

/// Payload emitted when a task status changes.
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskStatusPayload {
    /// Unique session id.
    pub session_id: String,
    /// Stable task identifier.
    pub task_id: String,
    /// Renderer region for the task output.
    pub region_id: String,
    /// Status such as `"running"`, `"success"`, `"skipped"`, `"failed"`, or `"stopped"`.
    pub status: String,
    /// Process exit code when available.
    pub exit_code: Option<i32>,
    /// Error message when the task failed before producing an exit code.
    pub error: Option<String>,
    /// RFC 3339 start timestamp when available.
    pub started_at: Option<String>,
    /// RFC 3339 finish timestamp when available.
    pub finished_at: Option<String>,
    /// Elapsed task runtime in milliseconds when available.
    pub duration_ms: Option<u64>,
}

/// Payload emitted when a terminal session finishes.
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionFinishedPayload {
    /// Unique session id.
    pub session_id: String,
    /// Whether every required task completed successfully.
    pub success: bool,
}

/// Payload emitted when the terminal dashboard is cleared.
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DashboardClearedPayload {
    /// Cleared session id, or `None` when no session was active.
    pub session_id: Option<String>,
}

/// Payload emitted when an updater workflow has launched the backend.
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackendReadyPayload {
    /// IPv4 loopback address used by the local backend.
    pub base_backend_addr: String,
    /// Dynamically selected local backend port.
    pub base_backend_port: u16,
}

/// Events consumed by the renderer loop.
#[derive(Clone)]
pub enum RendererEvent {
    /// The full workflow graph is known before task execution starts.
    WorkflowPlanned(WorkflowPlan),
    /// Hold output for the listed regions until they are flushed.
    BufferRegions {
        /// Region ids to mark as buffered.
        region_ids: Vec<String>,
    },
    /// A task started and should be added to the dashboard.
    TaskStarted(TaskSpec),
    /// Raw task output bytes.
    Output {
        /// Stable task identifier.
        task_id: String,
        /// Renderer region receiving the output.
        region_id: String,
        /// Raw output bytes.
        chunk: Vec<u8>,
    },
    /// A task finished and should emit final status.
    TaskFinished {
        /// Stable task identifier.
        task_id: String,
        /// Renderer region for the finished task.
        region_id: String,
        /// Final task status.
        status: String,
        /// Process exit code when available.
        exit_code: Option<i32>,
        /// Error message when available.
        error: Option<String>,
    },
    /// The full session finished.
    SessionFinished {
        /// Whether the session succeeded.
        success: bool,
    },
    /// Updater backend launched and is ready for frontend authentication.
    BackendReady {
        /// Local backend address.
        base_backend_addr: String,
        /// Local backend port.
        base_backend_port: u16,
    },
    /// Flush buffered regions back into the dashboard snapshot.
    FlushRegions {
        /// Region ids to flush.
        region_ids: Vec<String>,
    },
    /// Resize the renderer viewport.
    Resize {
        /// New row count.
        rows: u16,
        /// New column count.
        cols: u16,
    },
    /// Stop the renderer loop.
    Shutdown,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// Handles the term state defaults to no session or size workflow.
    #[test]
    fn term_state_defaults_to_no_session_or_size() {
        let state = TermState::default();

        assert_eq!(state.current_session_id, None);
        assert!(state.tasks.is_empty());
        assert!(state.renderer_tx.is_none());
        assert_eq!(state.rows, 0);
        assert_eq!(state.cols, 0);
    }

    /// Handles the task completion clones task result workflow.
    #[test]
    fn task_completion_clones_task_result() {
        let completion = TaskCompletion {
            task_id: "task".to_string(),
            success: true,
        };
        let cloned = completion.clone();

        assert_eq!(cloned.task_id, "task");
        assert!(cloned.success);
    }

    /// Handles the payloads serialize with camel case fields workflow.
    #[test]
    fn payloads_serialize_with_camel_case_fields() {
        let payload = TaskStatusPayload {
            session_id: "session".to_string(),
            task_id: "task".to_string(),
            region_id: "region".to_string(),
            status: "failed".to_string(),
            exit_code: Some(2),
            error: Some("boom".to_string()),
            started_at: Some("2026-06-09T00:00:00Z".to_string()),
            finished_at: None,
            duration_ms: Some(1234),
        };

        assert_eq!(
            serde_json::to_value(payload).unwrap(),
            json!({
                "sessionId": "session",
                "taskId": "task",
                "regionId": "region",
                "status": "failed",
                "exitCode": 2,
                "error": "boom",
                "startedAt": "2026-06-09T00:00:00Z",
                "finishedAt": null,
                "durationMs": 1234
            })
        );
    }

    /// Handles the task spec appends process commands workflow.
    #[test]
    fn task_spec_appends_process_commands() {
        let spec = TaskSpec {
            task_id: "task".to_string(),
            region_id: "region".to_string(),
            step_index: 1,
            step_total: 2,
            name: "Task".to_string(),
            command: "first".to_string(),
            program: "program".to_string(),
            args: vec!["one".to_string()],
            cwd: ".".to_string(),
            env: vec![("A".to_string(), "1".to_string())],
            detached: false,
            detached_pid_file: None,
            after: Vec::new(),
            running_region_max_lines: None,
            running_region_unlimited: false,
        }
        .after(TaskCommandSpec {
            command: "second".to_string(),
            program: "program".to_string(),
            args: vec!["two".to_string()],
            cwd: ".".to_string(),
            env: vec![("B".to_string(), "2".to_string())],
            detached: true,
            detached_pid_file: Some("pid.txt".to_string()),
        });

        let commands = spec.process_commands();

        assert_eq!(commands.len(), 2);
        assert_eq!(commands[0].command, "first");
        assert_eq!(commands[1].command, "second");
        assert_eq!(commands[1].args, ["two"]);
        assert!(commands[1].detached);
        assert_eq!(commands[1].detached_pid_file.as_deref(), Some("pid.txt"));
    }

    /// Handles the backend ready payload serializes with backend fields workflow.
    #[test]
    fn backend_ready_payload_serializes_with_backend_fields() {
        let payload = BackendReadyPayload {
            base_backend_addr: "127.0.0.1".to_string(),
            base_backend_port: 8190,
        };

        assert_eq!(
            serde_json::to_value(payload).unwrap(),
            json!({
                "baseBackendAddr": "127.0.0.1",
                "baseBackendPort": 8190
            })
        );
    }

    /// Handles the renderer event clone preserves payload workflow.
    #[test]
    fn renderer_event_clone_preserves_payload() {
        let event = RendererEvent::Resize { rows: 24, cols: 80 }.clone();

        match event {
            RendererEvent::Resize { rows, cols } => {
                assert_eq!(rows, 24);
                assert_eq!(cols, 80);
            }
            _ => panic!("expected resize event"),
        }
    }
}
