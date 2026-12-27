# Fabrica — Function & Module Reference: Local Cross-OS CI Preflight

First-principles reference for the local cross-OS CI checker (`src/preflight_exec.rs`, `src/preflight_opts.rs`, `src/preflight_plan.rs`, `src/preflight_report.rs`, `src/preflight.rs`).

---

## 1. Design First Principles

Cross-OS CI regressions on Windows, macOS, and Linux (including Arch Linux) stem from five predictable gaps: unformatted Rust code (`cargo fmt --check`), platform-gated compiler or clippy warnings (`#[cfg(unix)]`, `#[cfg(windows)]`, `#[cfg(target_os = "macos")]` under `-D warnings`), stale embedded `Velum` core stamps, tests assuming host `$HOME`/`USERPROFILE`/`XDG_*` state, and missing cross-targets that silently pass instead of reporting `NOT_INSTALLED`.

`fabrica preflight` closes those gaps locally with **zero external crates**, **zero `unsafe` code**, and **zero silent installs or network downloads**:
- Pure-`std` Rust crates emit `.rmeta` metadata during `cargo clippy --all-targets --target <triple> -- -D warnings` without requiring a foreign linker or OS VM, so all 3 OS `#[cfg(...)]` branches can be verified locally in seconds.
- `RUSTUP_AUTO_INSTALL=0` plus an upfront `rustup toolchain list` check guarantee that encountering an uninstalled `rust-toolchain.toml` channel NEVER triggers a silent download.
- Missing targets, toolchains, `rustfmt`, `clippy`, `velum`, or WSL distros report honest `NOT_INSTALLED` with the exact remediation command (and optional `--strict-targets` turns `NOT_INSTALLED` into exit `1`).

---

## 2. Module Responsibilities (`<500` Exec LOC, 1 Primary Type Each)

### `src/preflight_exec.rs` (`PreflightExec`, 454 exec LOC)
- **`PreflightExec::run(&ExecSpec)`:** Spawns subprocesses with explicit `cwd`, `env_clear()` + curated non-secret OS/toolchain allowlist, `CARGO_INCREMENTAL=0`, `CARGO_TERM_COLOR=never`, `RUSTUP_AUTO_INSTALL=0`, capped stdout/stderr `PipeCapture` threads (256 KiB cap, zero pipe-full deadlocks), and process-tree termination on timeout (`process_group(0)` + `SIGKILL` on Unix; trusted `System32\taskkill.exe /F /T` + `Child::kill()` on Windows).
- **`CleanHomeGuard`:** RAII scratch directory creating empty `HOME`, `USERPROFILE`, `APPDATA`, `LOCALAPPDATA`, and `XDG_{CONFIG,DATA,CACHE,STATE}_HOME` directories while preserving host `CARGO_HOME` and `RUSTUP_HOME`, and deleting the scratch directory on `Drop`. On Unix, prefers `XDG_RUNTIME_DIR` or `<real_home>/.cache` over shared `/tmp` so security-hardened tools refusing `/tmp` binaries pass cleanly.
- **WSL Helpers:** `resolve_wsl_exe` (strictly `System32\wsl.exe`), `decode_wsl_bytes` (UTF-16LE + UTF-8), `list_wsl_distros`, and `build_wsl_test_script` (passes Windows repo path strictly via `$1` with zero shell interpolation and isolates Linux `CARGO_TARGET_DIR` onto ephemeral Linux storage).

### `src/preflight_opts.rs` (`PreflightOptions`, 400 exec LOC)
- **`PreflightOptions::parse_cli`:** Parses `--project-root`, `--workspace-dir`, `--repos`, `--checks`, `--targets`, `--clean-home`/`--no-clean-home`, `--wsl`, `--wsl-distro`, `--strict-targets`, `--no-fail-fast`, `--jobs` (`1..=4`), `--wait-ms` (`1000..=3600000`, default `300000`), `--allow-home-root`, `--json`, `--verbose`. Rejects mutually exclusive `--project-root` + `--workspace-dir`, `--repos` without `--workspace-dir`, invalid target tokens, and invalid distro names with exit `2`.
- **`PreflightOptions::mcp_schema` & `parse_mcp`:** Enforces `additionalProperties: false`, bounds `wait_ms` to `1000..=120000` (default `60000`), and physically restricts MCP checks to `fmt`, `clippy`, and `embed` (policy-denying `test` and `wsl`).

### `src/preflight_plan.rs` (`PreflightPlan`, 474 exec LOC)
- **Repository Discovery:** Resolves single repos via `ecosystems::resolve_project_root` or direct non-symlink child Rust git repos inside `--workspace-dir` (validated via `velum::root::validate_root_path` and `path_guard::is_within_root`, hard-refusing `$HOME`/roots and failing loudly on missing `--repos` filter entries).
- **Toolchain & Target Matrix (`resolve_target_matrix`):** Reads `rust-toolchain.toml` / `rust-toolchain`, checks `rustup toolchain list` and `rustup target list --installed` per unique channel (cached across multi-repo runs), and falls back cleanly to `rustc -vV` on systems without `rustup` (such as Arch Linux `pacman -S rust`). Maps `windows`/`macos`/`linux` aliases to the active host ABI or installed cross-target triple.
- **Auto-Detected Velum Embed Mode (`EmbedMode`):** Detects `ConformanceLedger` (`conformance/core-stamps.txt` + `tests/embed_ledger.rs`), `VelumDirs` (`src/velum/mod.rs` and `crates/*/src/velum/mod.rs`), or `None` (`NOT_RUN`).

### `src/preflight_report.rs` (`PreflightReport`, 283 exec LOC)
- Aggregates 5-state `ToolLedgerState` counts (`pass`, `fail`, `not_installed`, `unsupported_env`, `not_run`), places `failures[]` ahead of `ledger[]` in `to_shaped_json` (`<= 4 KiB` CLI default, `<= 2 KiB` MCP default via `velum::compact`), formats concise terminal tables, and provides pure classifiers (`classify_clippy_failure`, `is_missing_rustfmt`, `extract_diagnostic_line`, `parse_wsl_distro_list`).

### `src/preflight.rs` (`PreflightRunner`, 481 exec LOC)
- Runs checks sequentially or with bounded concurrency (`std::thread::scope`, up to `--jobs 4`) under a single wall-clock deadline across `fmt`, cross-target `clippy`, `embed`, `--clean-home` `test`, and optional Windows `--wsl`.
- Classifies foreign C/SDK cross-compile errors cleanly as `UNSUPPORTED_ENV`, missing components/targets as `NOT_INSTALLED`, and genuine compiler/clippy/test failures as `FAIL`.
