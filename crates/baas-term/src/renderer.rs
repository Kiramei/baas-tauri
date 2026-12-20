//! Terminal-dashboard renderer.
//!
//! The renderer consumes task events, maintains per-region terminal buffers,
//! clips output to the configured viewport, and emits Tauri events containing
//! rendered dashboard snapshots.

use crate::constants::{
    ANSI_DASHBOARD_RESET, ANSI_RESET, DEFAULT_RUNNING_REGION_MAX_LINES, EVENT_TERM_CHUNK,
    EVENT_TERM_REGION_STABLE, EVENT_TERM_SESSION_FINISHED, EVENT_TERM_TASK_STARTED,
    EVENT_TERM_TASK_STATUS, EVENT_TERM_WORKFLOW_PLANNED, EVENT_UPDATER_BACKEND_READY,
    MIN_TERMINAL_COLS, MIN_TERMINAL_ROWS, REGION_MAX_KEPT_LINES, STATUS_RUNNING, TAB_WIDTH,
};
use crate::types::{
    BackendReadyPayload, DashboardLogPayload, RendererEvent, SessionFinishedPayload,
    StableRegionPayload, TaskSpec, TaskStartedPayload, TaskStatusPayload, WorkflowPlannedPayload,
};
use chrono::{DateTime, Utc};
use std::{
    collections::{HashMap, HashSet},
    fmt::Write as _,
    sync::{
        Arc, Mutex,
        mpsc::{Receiver, RecvTimeoutError},
    },
    time::Duration,
};
use tauri::{AppHandle, Emitter};

static OUTPUT_LOG: std::sync::OnceLock<fn(&str, &str)> = std::sync::OnceLock::new();

/// Observe the original workflow output, before dashboard redraws and clipping.
pub fn install_output_log(sink: fn(&str, &str)) {
    let _ = OUTPUT_LOG.set(sink);
}

#[derive(Default)]
pub(crate) struct OutputLog {
    pending: HashMap<String, Vec<u8>>,
}

impl OutputLog {
    pub(crate) fn record(&mut self, event: &RendererEvent) {
        if let Some(log) = OUTPUT_LOG.get() {
            self.record_to(event, *log);
        }
    }

    fn record_to(&mut self, event: &RendererEvent, mut log: impl FnMut(&str, &str)) {
        match event {
            RendererEvent::TaskStarted(spec) => log(&spec.task_id, &spec.name),
            RendererEvent::Output { task_id, chunk, .. } => {
                let bytes = self.pending.entry(task_id.clone()).or_default();
                bytes.extend_from_slice(chunk);
                // Keep split Unicode and escape sequences together, without
                // retaining an unbounded line from a child without newlines.
                let end = bytes
                    .iter()
                    .rposition(|b| matches!(b, b'\n' | b'\r'))
                    .map(|i| i + 1)
                    .unwrap_or_else(|| {
                        if bytes.len() >= 64 * 1024 {
                            bytes.len()
                        } else {
                            0
                        }
                    });
                if end > 0 {
                    let mut line = String::new();
                    append_plain_output(&mut line, &bytes[..end]);
                    bytes.drain(..end);
                    if !line.trim().is_empty() {
                        log(task_id, &line);
                    }
                }
            }
            RendererEvent::TaskFinished {
                task_id,
                status,
                error,
                exit_code,
                ..
            } => {
                if let Some(bytes) = self.pending.remove(task_id) {
                    Self::flush(task_id, &bytes, &mut log);
                }
                let mut line = format!("[{status}]");
                if let Some(code) = exit_code {
                    let _ = write!(line, " exit code {code}");
                }
                if let Some(error) = error {
                    let _ = write!(line, " {error}");
                }
                log(task_id, &line);
            }
            RendererEvent::SessionFinished { success } => {
                for (id, bytes) in self.pending.drain() {
                    Self::flush(&id, &bytes, &mut log);
                }
                log("workflow", if *success { "completed" } else { "failed" });
            }
            _ => {}
        }
    }

    fn flush(id: &str, bytes: &[u8], mut log: impl FnMut(&str, &str)) {
        if !bytes.is_empty() {
            let mut line = String::new();
            append_plain_output(&mut line, bytes);
            log(id, &line);
        }
    }
}

impl Drop for OutputLog {
    fn drop(&mut self) {
        if let Some(log) = OUTPUT_LOG.get() {
            for (id, bytes) in self.pending.drain() {
                Self::flush(&id, &bytes, *log);
            }
        }
    }
}

/// Returns the is csi final result.
fn is_csi_final(ch: char) -> bool {
    matches!(ch, '\u{40}'..='\u{7e}')
}

/// Handles the csi param workflow.
fn csi_param(params: &str, index: usize, default: usize) -> usize {
    let cleaned = params
        .trim_start_matches('?')
        .split(';')
        .nth(index)
        .unwrap_or_default();

    if cleaned.is_empty() {
        return default;
    }

    cleaned.parse::<usize>().unwrap_or(default)
}

/// Handles the fit ansi line workflow.
fn fit_ansi_line(line: &str, cols: usize) -> String {
    let mut fitted = truncate_ansi_line_to_visible_width(line, cols);
    fitted.push_str(ANSI_RESET);
    fitted
}

/// Handles the visible width workflow.
fn visible_width(text: &str) -> usize {
    let mut width = 0;
    let mut chars = text.chars().peekable();

    while let Some(ch) = chars.next() {
        if ch == '\x1b' {
            consume_ansi_sequence(&mut chars);
        } else {
            width += 1;
        }
    }

    width
}

/// Handles the truncate ansi line to visible width workflow.
fn truncate_ansi_line_to_visible_width(text: &str, max_width: usize) -> String {
    let mut output = String::new();
    let mut width = 0;
    let mut chars = text.chars().peekable();

    while let Some(ch) = chars.next() {
        if ch == '\x1b' {
            output.push(ch);
            collect_ansi_sequence(&mut chars, &mut output);
            continue;
        }

        if width >= max_width {
            break;
        }

        output.push(ch);
        width += 1;
    }

    output
}

/// Handles the ansi line suffix from visible width workflow.
fn ansi_line_suffix_from_visible_width(text: &str, start_width: usize) -> String {
    let mut output = String::new();
    let mut width = 0;
    let mut chars = text.chars().peekable();

    while let Some(ch) = chars.next() {
        if ch == '\x1b' {
            consume_ansi_sequence(&mut chars);
            continue;
        }

        if width >= start_width {
            output.push(ch);
        }

        width += 1;
    }

    output
}

/// Handles the consume ansi sequence workflow.
fn consume_ansi_sequence<I>(chars: &mut std::iter::Peekable<I>)
where
    I: Iterator<Item = char>,
{
    let Some(ch) = chars.next() else {
        return;
    };

    match ch {
        '[' => {
            for ch in chars.by_ref() {
                if is_csi_final(ch) {
                    break;
                }
            }
        }
        ']' => {
            let mut saw_esc = false;
            for ch in chars.by_ref() {
                if ch == '\u{7}' {
                    break;
                }
                if saw_esc && ch == '\\' {
                    break;
                }
                saw_esc = ch == '\x1b';
            }
        }
        _ => {}
    }
}

/// Handles the collect ansi sequence workflow.
fn collect_ansi_sequence<I>(chars: &mut std::iter::Peekable<I>, output: &mut String)
where
    I: Iterator<Item = char>,
{
    let Some(ch) = chars.next() else {
        return;
    };

    output.push(ch);

    match ch {
        '[' => {
            for ch in chars.by_ref() {
                output.push(ch);
                if is_csi_final(ch) {
                    break;
                }
            }
        }
        ']' => {
            let mut saw_esc = false;
            for ch in chars.by_ref() {
                output.push(ch);
                if ch == '\u{7}' {
                    break;
                }
                if saw_esc && ch == '\\' {
                    break;
                }
                saw_esc = ch == '\x1b';
            }
        }
        _ => {}
    }
}

/// Performs the emit dashboard chunk operation.
fn emit_dashboard_chunk(app: &AppHandle, session_id: &str, pending_chunk: &mut String) {
    if pending_chunk.is_empty() {
        return;
    }
    let chunk = std::mem::take(pending_chunk);
    let _ = app.emit(
        EVENT_TERM_CHUNK,
        DashboardLogPayload {
            session_id: session_id.to_string(),
            chunk,
        },
    );
}

/// Performs the emit stable region operation.
fn emit_stable_region(
    app: &AppHandle,
    session_id: &str,
    task_id: &str,
    snapshot: Option<StableRegionSnapshot>,
) {
    let Some(snapshot) = snapshot else {
        return;
    };
    let _ = app.emit(
        EVENT_TERM_REGION_STABLE,
        StableRegionPayload {
            session_id: session_id.to_string(),
            task_id: task_id.to_string(),
            region_id: snapshot.region_id,
            title: snapshot.title,
            lines: snapshot.lines,
        },
    );
}

/// The full text captured from one terminal session, independent of its viewport.
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TranscriptSnapshot {
    pub revision: u64,
    pub text: String,
}

#[derive(Default)]
pub struct TerminalTranscript {
    revision: u64,
    tasks: Vec<TaskTranscript>,
    session_status: Option<bool>,
}

struct TaskTranscript {
    id: String,
    heading: Option<String>,
    output: Vec<u8>,
    statuses: Vec<String>,
}

impl TerminalTranscript {
    fn task(&mut self, id: &str) -> &mut TaskTranscript {
        let index = self
            .tasks
            .iter()
            .position(|task| task.id == id)
            .unwrap_or_else(|| {
                self.tasks.push(TaskTranscript {
                    id: id.to_owned(),
                    heading: None,
                    output: Vec::new(),
                    statuses: Vec::new(),
                });
                self.tasks.len() - 1
            });
        &mut self.tasks[index]
    }

    fn record(&mut self, event: &RendererEvent) {
        match event {
            RendererEvent::TaskStarted(spec) => {
                let task = self.task(&spec.task_id);
                if task.heading.is_some() {
                    return;
                }
                task.heading = Some(format!(
                    "[{:02}/{:02}] {}",
                    spec.step_index, spec.step_total, spec.name
                ));
            }
            RendererEvent::Output { task_id, chunk, .. } if !chunk.is_empty() => {
                self.task(task_id).output.extend_from_slice(chunk);
            }
            RendererEvent::TaskFinished {
                task_id,
                status,
                exit_code,
                error,
                ..
            } => {
                let mut message = format!("[{status}]");
                if let Some(code) = exit_code {
                    let _ = write!(message, " exit code {code}");
                }
                if let Some(error) = error {
                    let _ = write!(message, " {error}");
                }
                self.task(task_id).statuses.push(message);
            }
            RendererEvent::SessionFinished { success } => self.session_status = Some(*success),
            _ => return,
        }
        self.revision += 1;
    }

    pub fn snapshot_after(&self, revision: u64) -> Option<TranscriptSnapshot> {
        if self.revision <= revision {
            return None;
        }
        let mut text = String::new();
        for task in &self.tasks {
            let _ = writeln!(text, "{}", task.heading.as_deref().unwrap_or(&task.id));
            append_plain_output(&mut text, &task.output);
            if !text.ends_with('\n') {
                text.push('\n');
            }
            for status in &task.statuses {
                let _ = writeln!(text, "{status}");
            }
            text.push('\n');
        }
        if let Some(success) = self.session_status {
            text.push_str(if success {
                "[workflow completed]"
            } else {
                "[workflow failed]"
            });
        }
        Some(TranscriptSnapshot {
            revision: self.revision,
            text,
        })
    }
}

fn append_plain_output(text: &mut String, bytes: &[u8]) {
    // Decode all chunks together so a character or terminal escape can span reads.
    let output = String::from_utf8_lossy(bytes);
    let mut chars = output.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '\x1b' => consume_ansi_sequence(&mut chars),
            // Preserve earlier progress/error lines even when the terminal rewrites them.
            '\r' if chars.peek() != Some(&'\n') => text.push('\n'),
            '\n' | '\t' => text.push(ch),
            ch if !ch.is_control() => text.push(ch),
            _ => {}
        }
    }
}

/// Runs the renderer event loop for a single session.
///
/// The loop receives [`RendererEvent`] values, updates the in-memory dashboard,
/// and emits serialized Tauri events such as `"term:chunk"` and
/// `"term:task-status"`. It keeps capturing output after the dashboard finishes until
/// the sender closes or a shutdown event is received.
pub fn renderer_loop(
    app: AppHandle,
    session_id: String,
    rx: Receiver<RendererEvent>,
    rows: u16,
    cols: u16,
    transcript: Option<Arc<Mutex<TerminalTranscript>>>,
) {
    let mut renderer = SessionRenderer::new(rows, cols);
    let mut output_log = OutputLog::default();
    let mut task_started_at = HashMap::<String, DateTime<Utc>>::new();
    let mut pending_chunk = String::new();
    let mut finished = false;

    loop {
        let event = if pending_chunk.is_empty() {
            match rx.recv() {
                Ok(event) => event,
                Err(_) => break,
            }
        } else {
            match rx.recv_timeout(Duration::from_millis(16)) {
                Ok(event) => event,
                Err(RecvTimeoutError::Timeout) => {
                    emit_dashboard_chunk(&app, &session_id, &mut pending_chunk);
                    continue;
                }
                Err(RecvTimeoutError::Disconnected) => break,
            }
        };
        output_log.record(&event);
        if matches!(event, RendererEvent::Shutdown) {
            emit_dashboard_chunk(&app, &session_id, &mut pending_chunk);
            break;
        }
        if (!finished || !matches!(event, RendererEvent::SessionFinished { .. }))
            && let Some(mut transcript) =
                transcript.as_ref().and_then(|capture| capture.lock().ok())
        {
            transcript.record(&event);
        }
        if finished {
            continue;
        }
        match event {
            RendererEvent::WorkflowPlanned(plan) => {
                emit_dashboard_chunk(&app, &session_id, &mut pending_chunk);
                let _ = app.emit(
                    EVENT_TERM_WORKFLOW_PLANNED,
                    WorkflowPlannedPayload {
                        session_id: session_id.clone(),
                        nodes: plan.nodes,
                        edges: plan.edges,
                    },
                );
            }
            RendererEvent::BufferRegions { region_ids } => {
                renderer.buffer_regions(region_ids);
            }
            RendererEvent::TaskStarted(spec) => {
                emit_dashboard_chunk(&app, &session_id, &mut pending_chunk);
                // Repository planning can start a logical node before its concrete
                // process command is known. Ignore the process hand-off event so
                // timing and buffered planning output remain attached to one node.
                if task_started_at.contains_key(&spec.task_id) {
                    continue;
                }
                let started = Utc::now();
                let started_at = Some(started.to_rfc3339());
                task_started_at.insert(spec.task_id.clone(), started);
                let _ = app.emit(
                    EVENT_TERM_TASK_STARTED,
                    TaskStartedPayload {
                        session_id: session_id.clone(),
                        task_id: spec.task_id.clone(),
                        region_id: spec.region_id.clone(),
                        step_index: spec.step_index,
                        step_total: spec.step_total,
                        name: spec.name.clone(),
                        command: spec.command.clone(),
                        status: STATUS_RUNNING.to_string(),
                    },
                );

                let chunk = renderer.start_region(&spec);
                pending_chunk.push_str(&chunk);

                let _ = app.emit(
                    EVENT_TERM_TASK_STATUS,
                    TaskStatusPayload {
                        session_id: session_id.clone(),
                        task_id: spec.task_id,
                        region_id: spec.region_id,
                        status: STATUS_RUNNING.to_string(),
                        exit_code: None,
                        error: None,
                        started_at,
                        finished_at: None,
                        duration_ms: None,
                    },
                );
            }
            RendererEvent::Output {
                task_id,
                region_id,
                chunk,
            } => {
                let clean = renderer.push_output(&task_id, &region_id, &chunk);
                if !clean.is_empty() {
                    pending_chunk.push_str(&clean);
                    if pending_chunk.len() >= 65_536 {
                        emit_dashboard_chunk(&app, &session_id, &mut pending_chunk);
                    }
                }
            }
            RendererEvent::TaskFinished {
                task_id,
                region_id,
                status,
                exit_code,
                error,
            } => {
                emit_dashboard_chunk(&app, &session_id, &mut pending_chunk);
                let clean = renderer.finish_region(&task_id);
                if !clean.is_empty() {
                    pending_chunk.push_str(&clean);
                    emit_dashboard_chunk(&app, &session_id, &mut pending_chunk);
                }
                let region_id = if region_id.is_empty() {
                    renderer.region_id_for(&task_id).unwrap_or_default()
                } else {
                    region_id
                };
                emit_stable_region(
                    &app,
                    &session_id,
                    &task_id,
                    renderer.stable_region_snapshot(&region_id),
                );
                let finished = Utc::now();
                let started_at = task_started_at.remove(&task_id);
                let duration_ms = started_at
                    .and_then(|started| (finished - started).to_std().ok())
                    .map(|duration| duration.as_millis().min(u128::from(u64::MAX)) as u64);
                let _ = app.emit(
                    EVENT_TERM_TASK_STATUS,
                    TaskStatusPayload {
                        session_id: session_id.clone(),
                        task_id,
                        region_id,
                        status,
                        exit_code,
                        error,
                        started_at: None,
                        finished_at: Some(finished.to_rfc3339()),
                        duration_ms,
                    },
                );
            }
            RendererEvent::SessionFinished { success } => {
                emit_dashboard_chunk(&app, &session_id, &mut pending_chunk);
                let _ = app.emit(
                    EVENT_TERM_SESSION_FINISHED,
                    SessionFinishedPayload {
                        session_id: session_id.clone(),
                        success,
                    },
                );
                let chunk = renderer.render_completed_snapshot();
                if !chunk.is_empty() {
                    pending_chunk.push_str(&chunk);
                    emit_dashboard_chunk(&app, &session_id, &mut pending_chunk);
                }
                if transcript.is_none() {
                    break;
                }
                renderer = SessionRenderer::new(rows, cols);
                task_started_at.clear();
                finished = true;
            }
            RendererEvent::BackendReady {
                base_backend_addr,
                base_backend_port,
            } => {
                emit_dashboard_chunk(&app, &session_id, &mut pending_chunk);
                let _ = app.emit(
                    EVENT_UPDATER_BACKEND_READY,
                    BackendReadyPayload {
                        base_backend_addr,
                        base_backend_port,
                    },
                );
            }
            RendererEvent::FlushRegions { region_ids } => {
                let chunk = renderer.flush_regions(&region_ids);
                if !chunk.is_empty() {
                    pending_chunk.push_str(&chunk);
                    emit_dashboard_chunk(&app, &session_id, &mut pending_chunk);
                }
                for region_id in region_ids {
                    let task_id = renderer
                        .task_id_for_region(&region_id)
                        .unwrap_or_else(|| region_id.clone());
                    emit_stable_region(
                        &app,
                        &session_id,
                        &task_id,
                        renderer.stable_region_snapshot(&region_id),
                    );
                }
            }
            RendererEvent::Resize { rows, cols } => {
                renderer.resize(rows, cols);
            }
            RendererEvent::Shutdown => unreachable!(),
        }
    }
}

#[derive(Debug)]
enum EscapeBuffer {
    Esc,
    Csi(String),
    Osc { saw_esc: bool },
}

struct RegionBuffer {
    lines: Vec<String>,
    row: usize,
    col: usize,
    escape_buffer: Option<EscapeBuffer>,
    max_kept_lines: usize,
    running_max_lines: usize,
    running_unlimited: bool,
}

impl RegionBuffer {
    /// Handles the new workflow.
    fn new() -> Self {
        Self {
            lines: vec![String::new()],
            row: 0,
            col: 0,
            escape_buffer: None,
            max_kept_lines: REGION_MAX_KEPT_LINES,
            running_max_lines: DEFAULT_RUNNING_REGION_MAX_LINES,
            running_unlimited: false,
        }
    }

    /// Handles the push workflow.
    fn push(&mut self, text: &str) {
        for ch in text.chars() {
            if self.consume_escape(ch) {
                continue;
            }

            match ch {
                '\x1b' => {
                    self.escape_buffer = Some(EscapeBuffer::Esc);
                }
                '\r' => {
                    self.col = 0;
                }
                '\n' => {
                    self.row += 1;
                    self.col = 0;
                    self.ensure_cursor();
                    self.truncate_history();
                }
                '\u{8}' => {
                    if self.col > 0 {
                        self.col -= 1;
                        self.truncate_current_line_to_col();
                    }
                }
                '\t' => {
                    let spaces = TAB_WIDTH - (self.col % TAB_WIDTH);
                    for _ in 0..spaces {
                        self.write_char(' ');
                    }
                }
                ch if ch.is_control() => {}
                _ => {
                    self.write_char(ch);
                }
            }
        }
    }

    /// Handles the finish workflow.
    fn finish(&mut self) {
        self.escape_buffer = None;
    }

    /// Handles the render lines workflow.
    fn render_lines(&self, max_lines: Option<usize>, cols: usize) -> Vec<String> {
        let mut lines = self.lines.clone();

        while lines.len() > 1 && lines.last().map(|line| line.is_empty()).unwrap_or(false) {
            lines.pop();
        }

        let start = max_lines
            .map(|max_lines| lines.len().saturating_sub(max_lines))
            .unwrap_or(0);

        lines[start..]
            .iter()
            .map(|line| fit_ansi_line(line, cols))
            .collect()
    }

    /// Handles the consume escape workflow.
    fn consume_escape(&mut self, ch: char) -> bool {
        let Some(buffer) = self.escape_buffer.take() else {
            return false;
        };

        match buffer {
            EscapeBuffer::Esc => match ch {
                '[' => {
                    self.escape_buffer = Some(EscapeBuffer::Csi(String::new()));
                }
                ']' => {
                    self.escape_buffer = Some(EscapeBuffer::Osc { saw_esc: false });
                }
                '\x1b' => {
                    self.escape_buffer = Some(EscapeBuffer::Esc);
                }
                _ => {}
            },
            EscapeBuffer::Csi(mut sequence) => {
                sequence.push(ch);
                if is_csi_final(ch) {
                    self.apply_csi(&sequence);
                } else {
                    self.escape_buffer = Some(EscapeBuffer::Csi(sequence));
                }
            }
            EscapeBuffer::Osc { saw_esc } => {
                if ch == '\u{7}' {
                    return true;
                }

                if saw_esc && ch == '\\' {
                    return true;
                }

                self.escape_buffer = Some(EscapeBuffer::Osc {
                    saw_esc: ch == '\x1b',
                });
            }
        }

        true
    }

    /// Performs the apply csi operation.
    fn apply_csi(&mut self, sequence: &str) {
        let Some(command) = sequence.chars().last() else {
            return;
        };

        let params = &sequence[..sequence.len().saturating_sub(command.len_utf8())];

        match command {
            'A' => {
                let amount = csi_param(params, 0, 1);
                self.row = self.row.saturating_sub(amount);
                self.ensure_cursor();
            }
            'B' => {
                let amount = csi_param(params, 0, 1);
                self.row += amount;
                self.ensure_cursor();
            }
            'C' => {
                let amount = csi_param(params, 0, 1);
                self.col += amount;
                self.ensure_cursor();
            }
            'D' => {
                let amount = csi_param(params, 0, 1);
                self.col = self.col.saturating_sub(amount);
                self.ensure_cursor();
            }
            'E' => {
                let amount = csi_param(params, 0, 1);
                self.row += amount;
                self.col = 0;
                self.ensure_cursor();
            }
            'F' => {
                let amount = csi_param(params, 0, 1);
                self.row = self.row.saturating_sub(amount);
                self.col = 0;
                self.ensure_cursor();
            }
            'G' => {
                let column = csi_param(params, 0, 1);
                self.col = column.saturating_sub(1);
                self.ensure_cursor();
            }
            'H' | 'f' => {
                let row = csi_param(params, 0, 1);
                let column = csi_param(params, 1, 1);
                self.row = row.saturating_sub(1);
                self.col = column.saturating_sub(1);
                self.ensure_cursor();
            }
            'J' => {
                self.erase_display(params);
            }
            'K' => {
                self.erase_line(params);
            }
            'm' => {
                self.push_sgr(sequence);
            }
            _ => {}
        }

        self.truncate_history();
    }

    /// Handles the erase display workflow.
    fn erase_display(&mut self, params: &str) {
        let mode = csi_param(params, 0, 0);

        match mode {
            0 => {
                self.erase_line_from_cursor();
                for index in (self.row + 1)..self.lines.len() {
                    self.lines[index].clear();
                }
            }
            1 => {
                for index in 0..self.row {
                    self.lines[index].clear();
                }
                self.erase_line_to_cursor();
            }
            2 | 3 => {
                self.lines.clear();
                self.lines.push(String::new());
                self.row = 0;
                self.col = 0;
            }
            _ => {}
        }

        self.ensure_cursor();
    }

    /// Handles the erase line workflow.
    fn erase_line(&mut self, params: &str) {
        let mode = csi_param(params, 0, 0);

        match mode {
            0 => self.erase_line_from_cursor(),
            1 => self.erase_line_to_cursor(),
            2 => {
                self.ensure_cursor();
                self.lines[self.row].clear();
            }
            _ => {}
        }
    }

    /// Handles the erase line from cursor workflow.
    fn erase_line_from_cursor(&mut self) {
        self.ensure_cursor();
        let line = &mut self.lines[self.row];
        *line = truncate_ansi_line_to_visible_width(line, self.col);
    }

    /// Handles the erase line to cursor workflow.
    fn erase_line_to_cursor(&mut self) {
        self.ensure_cursor();
        let line = &mut self.lines[self.row];
        let suffix = ansi_line_suffix_from_visible_width(line, self.col);
        *line = suffix;
        self.col = 0;
    }

    /// Handles the push sgr workflow.
    fn push_sgr(&mut self, sequence: &str) {
        self.ensure_cursor();
        self.lines[self.row].push_str("\x1b[");
        self.lines[self.row].push_str(sequence);
    }

    /// Performs the write char operation.
    fn write_char(&mut self, ch: char) {
        self.ensure_cursor();

        let visible_width = visible_width(&self.lines[self.row]);
        if self.col < visible_width {
            let prefix = truncate_ansi_line_to_visible_width(&self.lines[self.row], self.col);
            self.lines[self.row] = prefix;
        } else if self.col > visible_width {
            let padding = self.col - visible_width;
            self.lines[self.row].push_str(&" ".repeat(padding));
        }

        self.lines[self.row].push(ch);
        self.col += 1;
    }

    /// Handles the truncate current line to col workflow.
    fn truncate_current_line_to_col(&mut self) {
        self.ensure_cursor();
        let line = &mut self.lines[self.row];
        *line = truncate_ansi_line_to_visible_width(line, self.col);
    }

    /// Performs the ensure cursor operation.
    fn ensure_cursor(&mut self) {
        if self.lines.is_empty() {
            self.lines.push(String::new());
            self.row = 0;
            self.col = 0;
        }

        while self.row >= self.lines.len() {
            self.lines.push(String::new());
        }
    }

    /// Handles the truncate history workflow.
    fn truncate_history(&mut self) {
        if self.lines.len() <= self.max_kept_lines {
            return;
        }

        let overflow = self.lines.len() - self.max_kept_lines;
        self.lines.drain(0..overflow);
        self.row = self.row.saturating_sub(overflow);
    }
}

struct StableRegionSnapshot {
    region_id: String,
    title: String,
    lines: Vec<String>,
}

struct SessionRenderer {
    regions: HashMap<String, RegionBuffer>,
    titles: HashMap<String, String>,
    task_regions: HashMap<String, String>,
    buffered_regions: HashSet<String>,
    stable_regions_emitted: HashSet<String>,
    region_order: Vec<String>,
    rows: usize,
    cols: usize,
}

impl SessionRenderer {
    /// Handles the new workflow.
    fn new(rows: u16, cols: u16) -> Self {
        Self {
            regions: HashMap::new(),
            titles: HashMap::new(),
            task_regions: HashMap::new(),
            buffered_regions: HashSet::new(),
            stable_regions_emitted: HashSet::new(),
            region_order: Vec::new(),
            rows: usize::from(rows.max(MIN_TERMINAL_ROWS)),
            cols: usize::from(cols.max(MIN_TERMINAL_COLS)),
        }
    }

    /// Handles the resize workflow.
    fn resize(&mut self, rows: u16, cols: u16) {
        self.rows = usize::from(rows.max(MIN_TERMINAL_ROWS));
        self.cols = usize::from(cols.max(MIN_TERMINAL_COLS));
    }

    /// Handles the buffer regions workflow.
    fn buffer_regions(&mut self, region_ids: Vec<String>) {
        for region_id in region_ids {
            self.buffered_regions.insert(region_id);
        }
    }

    /// Performs the start region operation.
    fn start_region(&mut self, spec: &TaskSpec) -> String {
        let title = format!(
            "[{:02}/{:02}] {}",
            spec.step_index, spec.step_total, spec.name
        );
        let region = self
            .regions
            .entry(spec.region_id.clone())
            .or_insert_with(RegionBuffer::new);
        region.running_unlimited = spec.running_region_unlimited;
        region.running_max_lines = spec
            .running_region_max_lines
            .unwrap_or(DEFAULT_RUNNING_REGION_MAX_LINES)
            .max(1);
        self.titles.insert(spec.region_id.clone(), title);
        self.task_regions
            .insert(spec.task_id.clone(), spec.region_id.clone());
        if !self.region_order.contains(&spec.region_id) {
            self.region_order.push(spec.region_id.clone());
        }

        self.render_running_snapshot()
    }

    /// Handles the push output workflow.
    fn push_output(&mut self, task_id: &str, region_id: &str, bytes: &[u8]) -> String {
        let text = String::from_utf8_lossy(bytes);

        let Some(region) = self.regions.get_mut(region_id) else {
            return String::new();
        };

        region.push(&text);

        self.task_regions
            .entry(task_id.to_string())
            .or_insert_with(|| region_id.to_string());

        self.render_running_snapshot()
    }

    /// Handles the finish region workflow.
    fn finish_region(&mut self, task_id: &str) -> String {
        let Some(region_id) = self.task_regions.get(task_id).cloned() else {
            return String::new();
        };

        if let Some(region) = self.regions.get_mut(&region_id) {
            region.finish();
        }

        self.render_running_snapshot()
    }

    /// Handles the flush regions workflow.
    fn flush_regions(&mut self, region_ids: &[String]) -> String {
        for region_id in region_ids {
            if let Some(region) = self.regions.get_mut(region_id) {
                region.finish();
            }
            self.buffered_regions.remove(region_id);
        }

        self.render_running_snapshot()
    }

    /// Handles the region id for workflow.
    fn region_id_for(&self, task_id: &str) -> Option<String> {
        self.task_regions.get(task_id).cloned()
    }

    /// Handles the task id for region workflow.
    fn task_id_for_region(&self, region_id: &str) -> Option<String> {
        self.task_regions
            .iter()
            .find_map(|(task_id, known_region)| {
                if known_region == region_id {
                    Some(task_id.clone())
                } else {
                    None
                }
            })
    }

    /// Handles the stable region snapshot workflow.
    fn stable_region_snapshot(&mut self, region_id: &str) -> Option<StableRegionSnapshot> {
        if region_id.is_empty() || !self.stable_regions_emitted.insert(region_id.to_string()) {
            return None;
        }

        let title = self.titles.get(region_id).cloned().unwrap_or_default();
        let lines = self
            .regions
            .get(region_id)
            .map(|region| region.render_lines(None, usize::MAX))
            .unwrap_or_default();

        if title.is_empty() && lines.is_empty() {
            return None;
        }

        Some(StableRegionSnapshot {
            region_id: region_id.to_string(),
            title,
            lines,
        })
    }

    /// Handles the render running snapshot workflow.
    fn render_running_snapshot(&self) -> String {
        self.render_dashboard_snapshot(true)
    }

    /// Handles the render completed snapshot workflow.
    fn render_completed_snapshot(&self) -> String {
        self.render_dashboard_snapshot(false)
    }

    /// Handles the render dashboard snapshot workflow.
    fn render_dashboard_snapshot(&self, clip_to_view: bool) -> String {
        let mut lines = Vec::new();
        for region_id in &self.region_order {
            let block = self.render_region_lines(region_id, clip_to_view);
            if block.is_empty() {
                continue;
            }
            lines.extend(block);
        }

        if clip_to_view && lines.len() > self.rows {
            lines = lines.split_off(lines.len() - self.rows);
        }

        let mut snapshot = String::from(ANSI_DASHBOARD_RESET);
        if !lines.is_empty() {
            snapshot.push_str(&lines.join("\r\n"));
            if !clip_to_view || lines.len() < self.rows {
                snapshot.push_str("\r\n");
            }
        }
        snapshot
    }

    /// Handles the render region lines workflow.
    fn render_region_lines(&self, region_id: &str, running: bool) -> Vec<String> {
        let title = self.titles.get(region_id).cloned().unwrap_or_default();
        let body = self
            .regions
            .get(region_id)
            .map(|region| {
                region.render_lines(
                    if running && !region.running_unlimited {
                        Some(region.running_max_lines)
                    } else {
                        None
                    },
                    self.cols,
                )
            })
            .unwrap_or_default();

        if title.is_empty() && body.is_empty() {
            return Vec::new();
        }

        let mut output = Vec::new();
        if !title.is_empty() {
            output.push(fit_ansi_line(
                &format!("\x1b[1;36m{title}\x1b[0m"),
                self.cols,
            ));
        }

        output.extend(body);
        output
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::constants::DEFAULT_TASK_STEP_TOTAL;

    #[test]
    fn launch_log_captures_split_utf8_and_unfinished_output_before_session_exit() {
        let mut output = OutputLog::default();
        let mut lines = Vec::new();
        let mut collect = |id: &str, line: &str| lines.push((id.to_owned(), line.to_owned()));
        let bytes = "\x1b[32m更新\x1b[0m\rready\nlast".as_bytes();
        for chunk in [&bytes[..2], &bytes[2..6], &bytes[6..]] {
            output.record_to(
                &RendererEvent::Output {
                    task_id: "install".into(),
                    region_id: "install".into(),
                    chunk: chunk.to_vec(),
                },
                &mut collect,
            );
        }
        output.record_to(&RendererEvent::SessionFinished { success: true }, collect);
        assert_eq!(
            lines,
            [
                ("install".to_owned(), "更新\nready\n".to_owned()),
                ("install".to_owned(), "last".to_owned()),
                ("workflow".to_owned(), "completed".to_owned()),
            ]
        );
    }

    /// Handles the spec workflow.
    fn spec(task_id: &str, region_id: &str, step_index: u8, name: &str) -> TaskSpec {
        TaskSpec {
            task_id: task_id.to_string(),
            region_id: region_id.to_string(),
            step_index,
            step_total: DEFAULT_TASK_STEP_TOTAL,
            name: name.to_string(),
            command: "run".to_string(),
            program: "program".to_string(),
            args: Vec::new(),
            cwd: ".".to_string(),
            env: Vec::new(),
            detached: false,
            detached_pid_file: None,
            after: Vec::new(),
            running_region_max_lines: None,
            running_region_unlimited: false,
        }
    }

    #[test]
    fn transcript_keeps_earlier_stages_rewritten_output_and_late_errors() {
        let mut transcript = TerminalTranscript::default();
        let record_output = |transcript: &mut TerminalTranscript, task_id: &str, chunk: &[u8]| {
            transcript.record(&RendererEvent::Output {
                task_id: task_id.into(),
                region_id: task_id.into(),
                chunk: chunk.to_vec(),
            });
        };

        transcript.record(&RendererEvent::TaskStarted(spec(
            "download", "download", 1, "Download",
        )));
        for index in 0..(REGION_MAX_KEPT_LINES + 10) {
            record_output(
                &mut transcript,
                "download",
                format!("line {index}\r\n").as_bytes(),
            );
        }
        transcript.record(&RendererEvent::TaskFinished {
            task_id: "download".into(),
            region_id: "download".into(),
            status: "success".into(),
            exit_code: Some(0),
            error: None,
        });

        transcript.record(&RendererEvent::TaskStarted(spec(
            "launch", "launch", 2, "Launch",
        )));
        record_output(&mut transcript, "launch", b"starting\r\x1b[2K\x1b[31m");
        let error = "ImportError: 缺少依赖";
        let (first, second) = error.as_bytes().split_at("ImportError: ".len() + 1);
        record_output(&mut transcript, "launch", first);
        record_output(&mut transcript, "launch", second);
        record_output(&mut transcript, "launch", b"\x1b[0m\r\n");
        transcript.record(&RendererEvent::TaskFinished {
            task_id: "launch".into(),
            region_id: "launch".into(),
            status: "failed".into(),
            exit_code: Some(1),
            error: Some("Backend failed to start".into()),
        });
        transcript.record(&RendererEvent::SessionFinished { success: false });

        let before_late_output = transcript.snapshot_after(0).unwrap();
        assert_eq!(
            before_late_output
                .text
                .lines()
                .filter(|line| line.starts_with("line "))
                .count(),
            REGION_MAX_KEPT_LINES + 10
        );
        assert!(
            before_late_output
                .text
                .contains("starting\nImportError: 缺少依赖\n")
        );
        assert!(
            before_late_output
                .text
                .contains("[failed] exit code 1 Backend failed to start")
        );
        assert!(!before_late_output.text.contains('\x1b'));
        assert!(
            transcript
                .snapshot_after(before_late_output.revision)
                .is_none()
        );

        record_output(&mut transcript, "launch", b"late stderr line\n");
        let after_late_output = transcript
            .snapshot_after(before_late_output.revision)
            .unwrap();
        assert!(after_late_output.text.contains("late stderr line"));
        assert!(after_late_output.text.ends_with("[workflow failed]"));
    }

    /// Verifies the csi param parses defaults and private prefixes behavior.
    #[test]
    fn csi_param_parses_defaults_and_private_prefixes() {
        assert_eq!(csi_param("", 0, 1), 1);
        assert_eq!(csi_param("?25;7", 0, 1), 25);
        assert_eq!(csi_param("?25;7", 1, 1), 7);
        assert_eq!(csi_param("bad", 0, 9), 9);
    }

    /// Handles the visible width ignores csi and osc sequences workflow.
    #[test]
    fn visible_width_ignores_csi_and_osc_sequences() {
        assert_eq!(visible_width("\x1b[31mred\x1b[0m"), 3);
        assert_eq!(visible_width("a\x1b]0;title\u{7}b"), 2);
    }

    /// Handles the truncate preserves ansi sequences while limiting visible width workflow.
    #[test]
    fn truncate_preserves_ansi_sequences_while_limiting_visible_width() {
        assert_eq!(
            truncate_ansi_line_to_visible_width("\x1b[31mabcdef\x1b[0m", 3),
            "\x1b[31mabc"
        );
        assert_eq!(fit_ansi_line("\x1b[31mabcdef", 3), "\x1b[31mabc\x1b[0m");
    }

    /// Handles the suffix from visible width ignores ansi sequences workflow.
    #[test]
    fn suffix_from_visible_width_ignores_ansi_sequences() {
        assert_eq!(
            ansi_line_suffix_from_visible_width("\x1b[31mabcdef\x1b[0m", 3),
            "def"
        );
    }

    /// Verifies the region buffer handles newlines tabs backspace and carriage return behavior.
    #[test]
    fn region_buffer_handles_newlines_tabs_backspace_and_carriage_return() {
        let mut buffer = RegionBuffer::new();
        buffer.push("ab\tc\rZ\nxy\u{8}z");

        assert_eq!(buffer.render_lines(None, 80), vec!["Z\x1b[0m", "xz\x1b[0m"]);
    }

    /// Handles the region buffer applies cursor movement and erase line modes workflow.
    #[test]
    fn region_buffer_applies_cursor_movement_and_erase_line_modes() {
        let mut buffer = RegionBuffer::new();
        buffer.push("abcdef\x1b[3D\x1b[K");

        assert_eq!(buffer.render_lines(None, 80), vec!["abc\x1b[0m"]);

        let mut buffer = RegionBuffer::new();
        buffer.push("abcdef\x1b[3D\x1b[1K");

        assert_eq!(buffer.render_lines(None, 80), vec!["def\x1b[0m"]);

        let mut buffer = RegionBuffer::new();
        buffer.push("abcdef\x1b[2K");

        assert_eq!(buffer.render_lines(None, 80), vec!["\x1b[0m"]);
    }

    /// Handles the region buffer applies cursor position and display erase modes workflow.
    #[test]
    fn region_buffer_applies_cursor_position_and_display_erase_modes() {
        let mut buffer = RegionBuffer::new();
        buffer.push("one\ntwo\nthree\x1b[1;1Htop\x1b[J");

        assert_eq!(buffer.render_lines(None, 80), vec!["top\x1b[0m"]);

        let mut buffer = RegionBuffer::new();
        buffer.push("one\ntwo\x1b[2Jdone");

        assert_eq!(buffer.render_lines(None, 80), vec!["done\x1b[0m"]);
    }

    /// Handles the region buffer preserves sgr and drops incomplete escape on finish workflow.
    #[test]
    fn region_buffer_preserves_sgr_and_drops_incomplete_escape_on_finish() {
        let mut buffer = RegionBuffer::new();
        buffer.push("\x1b[31mred\x1b[0m\x1b[");
        buffer.finish();

        assert_eq!(
            buffer.render_lines(None, 80),
            vec!["\x1b[31mred\x1b[0m\x1b[0m"]
        );
    }

    /// Handles the region buffer trims history to max kept lines workflow.
    #[test]
    fn region_buffer_trims_history_to_max_kept_lines() {
        let mut buffer = RegionBuffer::new();
        buffer.max_kept_lines = 3;
        buffer.push("1\n2\n3\n4\n5");

        assert_eq!(buffer.lines.len(), 3);
        assert_eq!(
            buffer.render_lines(None, 80),
            vec!["3\x1b[0m", "4\x1b[0m", "5\x1b[0m"]
        );
    }

    /// Handles the session renderer clamps size and resizes workflow.
    #[test]
    fn session_renderer_clamps_size_and_resizes() {
        let mut renderer = SessionRenderer::new(0, 0);
        assert_eq!(renderer.rows, 1);
        assert_eq!(renderer.cols, 1);

        renderer.resize(32, 120);
        assert_eq!(renderer.rows, 32);
        assert_eq!(renderer.cols, 120);
    }

    /// Handles the session renderer renders regions in start order and clips running view workflow.
    #[test]
    fn session_renderer_renders_regions_in_start_order_and_clips_running_view() {
        let mut renderer = SessionRenderer::new(20, 80);
        renderer.start_region(&spec("task-a", "region-a", 1, "Alpha"));
        renderer.push_output("task-a", "region-a", b"a1\na2\na3\na4\na5\na6");
        renderer.start_region(&spec("task-b", "region-b", 2, "Beta"));
        renderer.push_output("task-b", "region-b", b"b1");

        let snapshot = renderer.render_running_snapshot();

        assert!(snapshot.starts_with("\x1b[H\x1b[2J"));
        assert!(snapshot.contains("[01/04] Alpha"));
        assert!(snapshot.contains("[02/04] Beta"));
        assert!(snapshot.contains("a2"));
        assert!(snapshot.contains("a6"));
        assert!(!snapshot.contains("a1"));
        // The default is five body lines plus one title, independently per region.
        assert_eq!(renderer.render_region_lines("region-a", true).len(), 6);
    }

    /// Handles the session renderer does not insert blank lines between regions workflow.
    #[test]
    fn session_renderer_does_not_insert_blank_lines_between_regions() {
        let mut renderer = SessionRenderer::new(20, 80);
        renderer.start_region(&spec("task-a", "region-a", 1, "Alpha"));
        renderer.push_output("task-a", "region-a", b"a1");
        renderer.start_region(&spec("task-b", "region-b", 2, "Beta"));
        renderer.push_output("task-b", "region-b", b"b1");

        let snapshot = renderer.render_running_snapshot();

        assert!(!snapshot.contains("a1\x1b[0m\r\n\r\n\x1b[1;36m[02/04] Beta"));
        assert!(snapshot.contains("a1\x1b[0m\r\n\x1b[1;36m[02/04] Beta"));
    }

    /// Handles the session renderer uses task running line limit workflow.
    #[test]
    fn session_renderer_uses_task_running_line_limit() {
        let mut renderer = SessionRenderer::new(20, 80);
        let spec = spec("task", "region", 1, "Lines").with_running_region_max_lines(2);
        renderer.start_region(&spec);
        renderer.push_output("task", "region", b"1\n2\n3\n4\n5\n6");

        let snapshot = renderer.render_running_snapshot();

        assert!(snapshot.contains("\r\n5\x1b[0m"));
        assert!(snapshot.contains("6"));
        assert!(!snapshot.contains("\r\n1\x1b[0m"));
        assert!(!snapshot.contains("\r\n4\x1b[0m"));
        assert_eq!(renderer.render_region_lines("region", true).len(), 3);
    }

    /// Handles the session renderer can disable task running line limit workflow.
    #[test]
    fn session_renderer_can_disable_task_running_line_limit() {
        let mut renderer = SessionRenderer::new(20, 80);
        let spec = spec("task", "region", 1, "Lines").without_running_region_limit();
        renderer.start_region(&spec);
        renderer.push_output("task", "region", b"1\n2\n3\n4\n5\n6");

        let snapshot = renderer.render_running_snapshot();

        assert!(snapshot.contains("\r\n1\x1b[0m"));
        assert!(snapshot.contains("\r\n6\x1b[0m"));
    }

    /// Handles the session renderer ignores output for unknown regions workflow.
    #[test]
    fn session_renderer_ignores_output_for_unknown_regions() {
        let mut renderer = SessionRenderer::new(24, 80);

        assert_eq!(renderer.push_output("task", "missing", b"hello"), "");
        assert_eq!(renderer.finish_region("missing"), "");
        assert_eq!(renderer.region_id_for("missing"), None);
    }

    /// Handles the session renderer tracks buffered regions and flushes them workflow.
    #[test]
    fn session_renderer_tracks_buffered_regions_and_flushes_them() {
        let mut renderer = SessionRenderer::new(24, 80);
        renderer.buffer_regions(vec!["region".to_string()]);
        renderer.start_region(&spec("task", "region", 1, "Buffered"));
        renderer.push_output("task", "region", b"hello");

        assert!(renderer.buffered_regions.contains("region"));
        let flushed = renderer.flush_regions(&["region".to_string()]);

        assert!(!renderer.buffered_regions.contains("region"));
        assert!(flushed.contains("[01/04] Buffered"));
        assert!(flushed.contains("hello"));
    }

    /// Handles the completed snapshot includes full region history workflow.
    #[test]
    fn completed_snapshot_includes_full_region_history() {
        let mut renderer = SessionRenderer::new(3, 80);
        renderer.start_region(&spec("task", "region", 1, "History"));
        renderer.push_output("task", "region", b"1\n2\n3\n4\n5\n6\n7");

        let snapshot = renderer.render_completed_snapshot();

        assert!(snapshot.contains("1"));
        assert!(snapshot.contains("7"));
    }

    /// Handles the stable region snapshot is full and emitted once workflow.
    #[test]
    fn stable_region_snapshot_is_full_and_emitted_once() {
        let mut renderer = SessionRenderer::new(3, 80);
        renderer.start_region(&spec("task", "region", 1, "History"));
        renderer.push_output("task", "region", b"1\n2\n3\n4\n5\n6\n7");
        renderer.finish_region("task");

        let snapshot = renderer.stable_region_snapshot("region").unwrap();

        assert_eq!(snapshot.region_id, "region");
        assert!(snapshot.title.contains("History"));
        assert_eq!(snapshot.lines.len(), 7);
        assert!(snapshot.lines[0].contains("1"));
        assert!(renderer.stable_region_snapshot("region").is_none());
    }
}
