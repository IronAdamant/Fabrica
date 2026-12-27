//! Fabrica: standalone pure-`std` declarative offline toolchain provisioner
//! (interactive TTY only), atomic non-clobbering greenfield/brownfield baseline
//! manager (`O_CREAT | O_EXCL`), and SecOps/SPDX compliance auditor.

#![forbid(unsafe_code)]

pub mod audit;
pub mod baseline;
pub mod baseline_templates;
pub mod catalog;
pub mod cli;
pub mod ecosystems;
pub mod git_exec;
pub mod mcp;
pub mod path_guard;
pub mod preflight;
pub mod preflight_exec;
pub mod preflight_opts;
pub mod preflight_plan;
pub mod preflight_report;
pub mod probe;
pub mod provision;
pub mod ready;
pub mod velum;
