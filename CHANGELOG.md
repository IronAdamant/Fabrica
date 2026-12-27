# Changelog

All notable changes to **Fabrica** (Declarative Offline Toolchain Provisioner, Local Cross-OS CI Checker, Non-Clobbering Baseline Manager & SecOps/SPDX Compliance Auditor — Backend `#18`) are documented in this file.

## [Unreleased]

### Added
- **Local Cross-OS CI Checker (`fabrica preflight` & read-only MCP `fabrica_preflight`):** Added `src/preflight_exec.rs`, `src/preflight_opts.rs`, `src/preflight_plan.rs`, `src/preflight_report.rs`, and `src/preflight.rs` (all `<500` exec LOC, `#![forbid(unsafe_code)]`, zero external deps) checking `cargo fmt --check`, 3-OS cross-target `cargo clippy --locked --all-targets --target <triple> -- -D warnings`, auto-detected Velum conformance (`embed`), `--clean-home` isolated host `cargo test --locked`, and optional Windows `--wsl` Linux testing with zero silent installs (`RUSTUP_AUTO_INSTALL=0`) and first-class `rustup` + Arch Linux system `rustc` support.

### Fixed
- **`ast-grep` / OS `sg` Collision Guard (`src/path_guard.rs`, `src/probe.rs`):** Skips Unix system `/usr/bin/sg`, `/bin/sg`, `/usr/sbin/sg`, `/sbin/sg` and unrelated `util-linux` / `shadow-utils` `sg` binaries during `ast-grep` probing while continuing to accept genuine `ast-grep` / `sg <semver>` binaries.

## [0.1.0] - 2026-12-26

### Added
- **Pure-`std` Zero-Dependency Rust Crate (`#![forbid(unsafe_code)]`, `Cargo.lock` = 1 package):** Two binaries (`fabrica`, `fabrica-mcp`) with strictly `<500` executable LOC per module and full `wiki-local/` documentation.
- **Offline Catalog & Environment Probe (`src/catalog.rs`, `src/ecosystems.rs`, `src/probe.rs`, `src/ready.rs`):** Embedded 26-tool offline catalog covering Rust, Python, JS/TS, Go, C/C++, Java, .NET, and SecOps tools; `PATH` + user-local probing with shadow/mismatch detection and zero network calls.
- **Greenfield/Brownfield Non-Clobbering Baseline Manager (`src/baseline.rs`, `src/baseline_templates.rs`):** Atomic `O_CREAT | O_EXCL` file creation (`create_new(true)`) guaranteeing existing project configs are never overwritten.
- **SecOps/SPDX Compliance Audit & Interactive TTY-Only Provisioner (`src/audit.rs`, `src/provision.rs`):** Generates fenced Markdown and CSV compliance reports confined inside `project_root`; interactive TTY-only provisioning refusing agent session env vars and strictly disallowed over MCP (`fabrica-mcp` is read-only).
- **Shared Suite Conventions (`src/cli.rs`, `src/mcp.rs`, `src/git_exec.rs`):** Embedded 21-file **`Velum v0.3.6`** core subset (`stamp=f8701c45...`), 5-state `HealthState`, per-call `project_root`, compact-by-default MCP output, local-first Windows `core.autocrlf`, and `>4 MiB` MCP `-32600` primitive `id` preservation.

### Security & Adversarial Hardening
- Completed Pass #1 Adversarial QA (`F1–F2`), Meta-Review #1 (`MR1-22`), Pass #2 Adversarial QA (`F-P2-1..6`), Combined Suites #1 & #2 (`C1-RT-4`, `C2-E2E-1`), and Meta-Review #2 (`Velum v0.3.6` sync), verified at **73/73** tests passing.
