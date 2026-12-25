//! Thin stdio JSON-RPC 2.0 entrypoint for the strictly read-only `fabrica-mcp` server.

#![forbid(unsafe_code)]

use std::env;
use std::process::ExitCode;

use fabrica::mcp::FabricaMcpHandler;
use fabrica::velum::mcp::{serve_stdio, Access};

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    match args.as_slice() {
        [] => {}
        [a] if a == "-h" || a == "--help" => {
            println!(
                "fabrica-mcp {} - strictly read-only stdio JSON-RPC 2.0 MCP server\n\
                 USAGE: fabrica-mcp",
                env!("CARGO_PKG_VERSION")
            );
            return ExitCode::SUCCESS;
        }
        [a] if a == "-V" || a == "--version" => {
            println!("fabrica-mcp {}", env!("CARGO_PKG_VERSION"));
            return ExitCode::SUCCESS;
        }
        other => {
            eprintln!(
                "fabrica-mcp error: unexpected argument(s): {} (try --help)",
                other.join(" ")
            );
            return ExitCode::from(2);
        }
    }
    let handler = FabricaMcpHandler::new();
    match serve_stdio(&handler, Access::ReadOnly) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("fabrica-mcp error: {err}");
            ExitCode::from(2)
        }
    }
}
