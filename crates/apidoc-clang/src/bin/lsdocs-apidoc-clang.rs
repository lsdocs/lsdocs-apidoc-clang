//! `lsdocs-apidoc-clang`: the C and C++ plugin as an executable.
//! `run-plugin` serves it; libclang is loaded when it documents headers,
//! not before.

use std::process::ExitCode;

fn main() -> ExitCode {
    lsdocs_plugin_sdk::main(lsdocs_apidoc_clang::plugin())
}
