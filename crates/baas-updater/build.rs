use std::{env, process::Command};

fn main() {
    println!("cargo:rerun-if-changed=../../scripts/docker/backend-runtime.rev");
    println!("cargo:rerun-if-changed=../../scripts/backend-runtime.mjs");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("macos") {
        return;
    }
    // Older backends need a Darwin peer. Build it from the same revision as
    // the other platform adapters and never write into service/transport.
    let status = Command::new("node")
        .args(["../../scripts/backend-runtime.mjs", "macos"])
        .arg(env::var_os("OUT_DIR").expect("Cargo OUT_DIR"))
        .status()
        .expect("prepare the pinned backend runtime with Node.js");
    assert!(status.success(), "failed to prepare the Darwin SHM adapter");
}
