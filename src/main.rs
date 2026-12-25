//! Thin CLI entrypoint for the `fabrica` binary.

#![forbid(unsafe_code)]

use std::process::ExitCode;

fn main() -> ExitCode {
    ExitCode::from(fabrica::cli::CliRunner::run_env())
}
