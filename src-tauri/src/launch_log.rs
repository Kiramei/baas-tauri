//! One append-only transcript per client launch. Unlike the live diagnostic
//! snapshots this includes installer output and profile logs, even off screen.
use chrono::Utc;
use std::{
    fs::{self, File, OpenOptions},
    io::{self, BufRead, BufReader, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    sync::OnceLock,
    time::Instant,
};

const KEEP: usize = 10;
const MAX_BYTES: u64 = 100_000_000;
// Leave a small amount of headroom when compacting a full-sized log. Otherwise
// every subsequent line would copy nearly 100 MB on the app's storage.
const HEADROOM: u64 = 2_000_000;
static CURRENT: OnceLock<LaunchLog> = OnceLock::new();

struct LaunchLog {
    path: PathBuf,
    lock: PathBuf,
    epoch_ms: i64,
    started: Instant,
    offset_ms: u64,
}

fn timestamp(ms: u64) -> String {
    format!(
        "+{:02}:{:02}:{:02}.{:03}",
        ms / 3_600_000,
        ms / 60_000 % 60,
        ms / 1_000 % 60,
        ms % 1_000
    )
}

fn push_lines(text: &mut String, ms: u64, tag: &str, message: &str) {
    use std::fmt::Write;
    let stamp = timestamp(ms);
    for line in message.lines() {
        let _ = writeln!(text, "{stamp} {tag} {line}");
    }
}

fn valid_name(name: &str) -> bool {
    // Only remove files that match our own complete filename grammar.
    let Some(id) = name
        .strip_prefix("baas-")
        .and_then(|s| s.strip_suffix(".log"))
    else {
        return false;
    };
    id.len() == 28
        && id.bytes().enumerate().all(|(i, b)| match i {
            8 | 15 | 19 => b == b'-',
            20.. => b.is_ascii_hexdigit(),
            _ => b.is_ascii_digit(),
        })
}

fn new_name() -> String {
    format!(
        "baas-{}-{}.log",
        Utc::now().format("%Y%m%d-%H%M%S-%3f"),
        &uuid::Uuid::new_v4().simple().to_string()[..8]
    )
}

fn files(dir: &Path) -> io::Result<Vec<PathBuf>> {
    let mut paths = Vec::new();
    for item in fs::read_dir(dir)? {
        let item = item?;
        if item.file_type()?.is_file() && item.file_name().to_str().is_some_and(valid_name) {
            paths.push(item.path());
        }
    }
    paths.sort_unstable_by(|a, b| b.cmp(a));
    Ok(paths)
}

fn locked(path: &Path) -> io::Result<File> {
    // The Android service uses flock on the same stable inode. Locking the log
    // itself would be racy when a compaction atomically replaces that file.
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)?;
    // std::fs::File::lock returns Unsupported on Android. Use the same
    // advisory lock as Python there and exercise that path on Unix hosts.
    #[cfg(unix)]
    {
        use std::os::fd::AsRawFd;
        loop {
            // SAFETY: file owns a live descriptor until after the call.
            if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX) } == 0 {
                break;
            }
            let error = io::Error::last_os_error();
            if error.kind() != io::ErrorKind::Interrupted {
                return Err(error);
            }
        }
    }
    #[cfg(not(unix))]
    file.lock()?;
    Ok(file)
}

impl LaunchLog {
    fn start(root: &Path, name: &str) -> io::Result<Self> {
        let dir = root.join("launches");
        fs::create_dir_all(&dir)?;
        let lock = root.join(".launch-log.lock");
        let _guard = locked(&lock)?;
        let path = dir.join(name);
        if !valid_name(name) || path.is_symlink() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "invalid launch log name",
            ));
        }
        // Android's service can be writing before Tauri finishes setting up.
        let mut options = OpenOptions::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        options.create(true).append(true).open(&path)?;
        for old in files(&dir)?
            .into_iter()
            .filter(|file| file != &path)
            .skip(KEEP - 1)
        {
            fs::remove_file(old)?;
        }
        // The UI process and the Android service share the UTC start in the
        // file name. Keep a monotonic clock for untimed messages thereafter.
        let now = Utc::now().timestamp_millis();
        let epoch_ms = chrono::NaiveDateTime::parse_from_str(&name[5..24], "%Y%m%d-%H%M%S-%3f")
            .map(|dt| dt.and_utc().timestamp_millis())
            .unwrap_or(now);
        Ok(Self {
            path,
            lock,
            epoch_ms,
            started: Instant::now(),
            offset_ms: (now - epoch_ms).max(0) as u64,
        })
    }

    fn elapsed(&self) -> u64 {
        self.offset_ms + self.started.elapsed().as_millis() as u64
    }

    fn relative(&self, epoch_ms: i64) -> u64 {
        (epoch_ms - self.epoch_ms).max(0) as u64
    }

    fn append(&self, bytes: &[u8], limit: u64, headroom: u64) -> io::Result<()> {
        if bytes.is_empty() {
            return Ok(());
        }
        let _guard = locked(&self.lock)?;
        if self.path.is_symlink() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "invalid launch log",
            ));
        }
        let replace_all = bytes.len() as u64 > limit;
        let bytes = newest(bytes, limit as usize);
        let length = self.path.metadata()?.len();
        if !replace_all && length + bytes.len() as u64 <= limit {
            return OpenOptions::new()
                .append(true)
                .open(&self.path)?
                .write_all(bytes);
        }
        let mut replacement = tempfile::NamedTempFile::new_in(self.path.parent().unwrap())?;
        let keep = (limit - bytes.len() as u64).saturating_sub(headroom);
        if !replace_all && keep > 0 {
            let mut reader = BufReader::new(File::open(&self.path)?);
            // If the cut lands exactly on a line boundary, keep the whole line.
            reader.seek(SeekFrom::Start(length - keep - 1))?;
            reader.skip_until(b'\n')?;
            io::copy(&mut reader, &mut replacement)?;
        }
        replacement.write_all(bytes)?;
        replacement.persist(&self.path)?;
        Ok(())
    }
}

// A single unusually large write may itself exceed the file budget. Keep
// complete lines if possible, otherwise keep the UTF-8 suffix of that line.
fn newest(bytes: &[u8], limit: usize) -> &[u8] {
    if bytes.len() <= limit {
        return bytes;
    }
    let cut = bytes.len() - limit;
    if let Some(end) = bytes[cut - 1..bytes.len() - 1]
        .iter()
        .position(|b| *b == b'\n')
    {
        return &bytes[cut + end..];
    }
    let mut start = cut;
    while start < bytes.len() && bytes[start] & 0xc0 == 0x80 {
        start += 1;
    }
    &bytes[start..]
}

pub(crate) fn initialize(root: &Path) {
    if CURRENT.get().is_some() {
        return;
    }
    #[cfg(target_os = "android")]
    let name = fs::read_to_string(root.join(".active-launch"))
        .ok()
        .filter(|name| valid_name(name))
        .unwrap_or_else(new_name);
    #[cfg(not(target_os = "android"))]
    let name = new_name();
    match LaunchLog::start(root, &name) {
        Ok(log) => {
            let _ = CURRENT.set(log);
            baas_term::renderer::install_output_log(terminal_output);
        }
        Err(error) => eprintln!("Could not start BAAS launch log: {error}"),
    }
}

fn current() -> Result<&'static LaunchLog, String> {
    CURRENT
        .get()
        .ok_or_else(|| "Launch log unavailable".to_owned())
}

#[derive(serde::Serialize)]
pub(crate) struct LogFile {
    name: String,
    bytes: u64,
}

#[tauri::command]
pub(crate) async fn launch_logs_list() -> Result<Vec<LogFile>, String> {
    let log = current()?;
    tauri::async_runtime::spawn_blocking(move || {
        let paths = files(log.path.parent().unwrap()).map_err(|e| e.to_string())?;
        Ok(paths
            .into_iter()
            .filter_map(|path| {
                Some(LogFile {
                    name: path.file_name()?.to_str()?.to_owned(),
                    bytes: path.metadata().ok()?.len(),
                })
            })
            .collect())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub(crate) async fn launch_logs_open(
    app: tauri::AppHandle,
    name: Option<String>,
) -> Result<(), String> {
    let dir = current()?.path.parent().unwrap();
    #[cfg(target_os = "android")]
    {
        let name = name.filter(|s| valid_name(s)).ok_or("Invalid log name")?;
        let path = dir.join(&name);
        if path.is_symlink() || !path.is_file() {
            return Err("Log file unavailable".to_string());
        }
        tauri::async_runtime::spawn_blocking(move || {
            crate::android_backend_service::share_launch_log(&app, &name)
        })
        .await
        .map_err(|e| e.to_string())?
    }
    #[cfg(not(mobile))]
    {
        use tauri_plugin_opener::OpenerExt;
        let _ = name;
        app.opener()
            .open_path(dir.to_string_lossy().into_owned(), None::<&str>)
            .map_err(|e| e.to_string())
    }
}

#[derive(serde::Deserialize)]
pub(crate) struct TaskLog {
    scope: String,
    time: String,
    level: String,
    message: String,
}

#[tauri::command]
pub(crate) async fn launch_logs_record(entries: Vec<TaskLog>) -> Result<(), String> {
    let log = current()?;
    tauri::async_runtime::spawn_blocking(move || {
        let mut text = String::new();
        for row in entries {
            let ms = chrono::DateTime::parse_from_rfc3339(&row.time)
                .map(|dt| log.relative(dt.timestamp_millis()))
                .unwrap_or_else(|_| log.elapsed());
            push_lines(
                &mut text,
                ms,
                &format!("[{}] [{}]", row.scope, row.level),
                &row.message,
            );
        }
        log.append(text.as_bytes(), MAX_BYTES, HEADROOM)
            .map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

pub(crate) fn write(text: &str) {
    if let Some(log) = CURRENT.get() {
        if let Err(error) = log.append(text.as_bytes(), MAX_BYTES, HEADROOM) {
            // Never recurse through system_log, or stop the updater for a log IO error.
            eprintln!("BAAS launch log: {error}");
        }
    }
}

pub(crate) fn system_entries(entries: &[crate::system_logs::SystemLogEntry]) {
    use std::fmt::Write;
    let Some(log) = CURRENT.get() else { return };
    let mut text = String::new();
    for entry in entries {
        let mut message = entry.message.clone();
        if let Some(details) = &entry.details {
            let _ = write!(message, " {details}");
        }
        push_lines(
            &mut text,
            log.relative(entry.timestamp_ms as i64),
            &format!("[{}:{}] [{}]", entry.source, entry.target, entry.level),
            &message,
        );
    }
    write(&text);
}

fn terminal_output(task: &str, message: &str) {
    let Some(log) = CURRENT.get() else { return };
    let mut text = String::new();
    push_lines(
        &mut text,
        log.elapsed(),
        &format!("[updater:{task}]"),
        message,
    );
    write(&text);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_launch_offsets_without_wrapping_and_prefixes_each_line() {
        assert_eq!(timestamp(1240), "+00:00:01.240");
        assert_eq!(timestamp(65008), "+00:01:05.008");
        assert_eq!(timestamp(360_000_123), "+100:00:00.123");
        let mut text = String::new();
        push_lines(&mut text, 65008, "[a]", "下载\n  next\r\n");
        assert_eq!(text, "+00:01:05.008 [a] 下载\n+00:01:05.008 [a]   next\n");
        let root = tempfile::tempdir().unwrap();
        let log = LaunchLog::start(root.path(), "baas-19700101-000001-123-12345678.log").unwrap();
        assert_eq!(log.epoch_ms, 1123);
        assert_eq!(log.relative(2363), 1240);
    }

    #[test]
    fn retains_ten_launches_and_never_truncates_an_early_android_record() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("launches");
        fs::create_dir_all(&dir).unwrap();
        assert!(valid_name(&new_name()));
        for name in ["../test.log", "baas-not-a-log.log", "unrelated.log"] {
            assert!(!valid_name(name));
            assert!(LaunchLog::start(root.path(), name).is_err());
        }
        fs::write(dir.join("unrelated.log"), "unrelated").unwrap();
        for index in 0..12 {
            let name = format!("baas-20261215-120000-{index:03}-12345678.log");
            fs::write(dir.join(&name), "early\n").unwrap();
            let log = LaunchLog::start(root.path(), &name).unwrap();
            log.append(b"current\n", 100, 0).unwrap();
            assert_eq!(fs::read_to_string(&log.path).unwrap(), "early\ncurrent\n");
        }
        let retained = files(&dir).unwrap();
        assert_eq!(retained.len(), 10);
        assert!(retained[0].ends_with("baas-20261215-120000-011-12345678.log"));
        assert!(retained[9].ends_with("baas-20261215-120000-002-12345678.log"));
        assert!(dir.join("unrelated.log").exists());
    }

    #[test]
    fn trims_whole_old_lines_and_handles_oversize_batches_and_utf8() {
        let root = tempfile::tempdir().unwrap();
        let log = LaunchLog::start(root.path(), &new_name()).unwrap();
        log.append("丢掉\n留住\n".as_bytes(), 14, 0).unwrap();
        log.append(b"new\n", 14, 0).unwrap();
        assert_eq!(fs::read_to_string(&log.path).unwrap(), "留住\nnew\n");
        log.append(b"much too long a first record\nend\n", 14, 0)
            .unwrap();
        assert_eq!(fs::read_to_string(&log.path).unwrap(), "end\n");
        assert_eq!(newest("丢掉留住\n".as_bytes(), 8), "留住\n".as_bytes());
        assert_eq!(newest(b"123\nabc\n", 4), b"abc\n");
    }

    #[test]
    fn hundred_megabyte_limit_drops_oldest_bytes_in_the_same_file() {
        let root = tempfile::tempdir().unwrap();
        let log = LaunchLog::start(root.path(), &new_name()).unwrap();
        let mut file = File::create(&log.path).unwrap();
        let data = b"latest\n";
        let cut = HEADROOM + data.len() as u64;
        file.write_all(b"oldest\n").unwrap();
        file.seek(SeekFrom::Start(cut - 1)).unwrap();
        file.write_all(b"\nkept\n").unwrap();
        file.seek(SeekFrom::Start(MAX_BYTES - 5)).unwrap();
        file.write_all(b"last\n").unwrap();
        drop(file);
        log.append(data, MAX_BYTES, HEADROOM).unwrap();
        let mut file = BufReader::new(File::open(&log.path).unwrap());
        assert_eq!(
            file.get_ref().metadata().unwrap().len(),
            MAX_BYTES - HEADROOM
        );
        let mut first = String::new();
        file.read_line(&mut first).unwrap();
        assert_eq!(first, "kept\n");
        file.seek(SeekFrom::End(-12)).unwrap();
        assert_eq!(
            file.lines().collect::<io::Result<Vec<_>>>().unwrap(),
            ["last", "latest"]
        );
        assert_eq!(files(log.path.parent().unwrap()).unwrap(), [log.path]);
    }

    #[test]
    fn concurrent_producers_survive_rollover() {
        let root = tempfile::tempdir().unwrap();
        let log = LaunchLog::start(root.path(), &new_name()).unwrap();
        std::thread::scope(|s| {
            for _ in 0..4 {
                s.spawn(|| {
                    for _ in 0..64 {
                        log.append("记录\n".as_bytes(), 700, 0).unwrap();
                    }
                });
            }
        });
        assert_eq!(fs::read_to_string(&log.path).unwrap(), "记录\n".repeat(100));
    }
}
