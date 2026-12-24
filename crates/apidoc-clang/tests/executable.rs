//! The `lsdocs-apidoc-clang` executable: `--version` names the plugin and
//! the protocol (it loads no libclang).

#![allow(clippy::unwrap_used)]

use std::process::Command;

#[test]
fn executable_reports_its_protocol() {
    let out = Command::new(env!("CARGO_BIN_EXE_lsdocs-apidoc-clang"))
        .arg("--version")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8(out.stdout).unwrap();
    assert!(stdout.contains("apidoc-clang"), "{stdout}");
    assert!(stdout.contains("protocol 0.10.0"), "{stdout}");
}
