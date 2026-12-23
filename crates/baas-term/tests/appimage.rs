//! Exercise both process builders without mutating the test runner's environment.
#![cfg(target_os = "linux")]

use baas_term::{
    processor::{ScriptCommand, configure_host_command, create_process_task, run_process_commands},
    types::TermState,
};
use std::{
    process::Command,
    sync::{Arc, Mutex, mpsc},
};

#[test]
fn appimage_host_children() {
    if std::env::var_os("BAAS_TEST_APPRUN_CHILD").is_none() {
        let status = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "appimage_host_children"])
            .env("BAAS_TEST_APPRUN_CHILD", "1")
            .env("APPDIR", "/mock/BAAS")
            .env("PYTHONHOME", "/mock/BAAS/usr/")
            .env("PYTHONPATH", "/mock/BAAS/usr/share/pyshared/:")
            .env("LD_LIBRARY_PATH", "/mock/BAAS/usr/lib/:/mock/BAAS2/lib:")
            .env("WEBKIT_EXEC_PATH", "/mock/BAAS/usr/lib/webkit")
            .status()
            .unwrap();
        assert!(status.success());
        return;
    }

    let check = r#"test -z "${PYTHONHOME+x}" && test -z "${PYTHONPATH+x}" &&
        test "$LD_LIBRARY_PATH" = /mock/BAAS2/lib &&
        test "$WEBKIT_EXEC_PATH" = /mock/BAAS/usr/lib/webkit"#;
    let mut command = Command::new("/bin/sh");
    configure_host_command(&mut command);
    assert!(command.args(["-c", check]).status().unwrap().success());

    let state = Arc::new(Mutex::new(TermState {
        current_session_id: Some("test".into()),
        rows: 24,
        cols: 80,
        ..TermState::default()
    }));
    let (tx, _rx) = mpsc::channel();
    let script = ScriptCommand {
        program: "/bin/sh".into(),
        args: vec!["-c".into(), check.into()],
        display: "check environment".into(),
        cwd: ".".into(),
        env: vec![],
        detached: false,
        detached_pid_file: None,
    };
    let task = create_process_task("test", "region", 1, "test", script);
    run_process_commands(&state, "test", task, &tx).unwrap();
    assert_eq!(std::env::var("PYTHONHOME").unwrap(), "/mock/BAAS/usr/");
}
