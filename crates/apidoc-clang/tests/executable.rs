//! The `lsdocs-apidoc-c` and `lsdocs-apidoc-cpp` executables: `--version`
//! names the plugin and the protocol (it loads no libclang).

#![allow(clippy::unwrap_used)]

use std::process::Command;

/// Runs `exe --version`; it succeeds, naming `builtin` and the protocol.
fn reports_its_protocol(exe: &str, builtin: &str) {
    let out = Command::new(exe).arg("--version").output().unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8(out.stdout).unwrap();
    assert!(stdout.contains(builtin), "{stdout}");
    assert!(stdout.contains("protocol 0.8.0"), "{stdout}");
}

#[test]
fn c_executable_reports_its_protocol() {
    reports_its_protocol(env!("CARGO_BIN_EXE_lsdocs-apidoc-c"), "apidoc-c");
}

#[test]
fn cpp_executable_reports_its_protocol() {
    reports_its_protocol(env!("CARGO_BIN_EXE_lsdocs-apidoc-cpp"), "apidoc-cpp");
}
