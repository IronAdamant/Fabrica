# Fabrica — Complete Project Documentation

> First-line invariant: **Read this file before any code change.** Fabrica is a pure-`std`, zero-external-dependency Rust declarative offline toolchain provisioner (interactive TTY only), non-clobbering greenfield/brownfield baseline manager (`O_CREAT | O_EXCL`), and SecOps/SPDX compliance auditor (Backend `#18`). Every Rust source file MUST stay strictly `<500` executable LOC, define at most one primary domain type, contain zero unresolved TODOs, and enforce `#![forbid(unsafe_code)]`.

Updated: 2026-12-27 (`v0.3.0` — added `fabrica preflight` local cross-OS CI checker and read-only MCP `fabrica_preflight`).

## Repository Documentation Policy

- **Root directory:** Strictly `README.md`, `COMPLETE_PROJECT_DOCUMENTATION.md`, and `LLM_Development.md` (no stray `.md` or `.txt` files at root; any future auxiliary notes go under `Text Files/`).
- **Wiki directory (`wiki-local/`):** Markdown only. Update relevant wiki pages, `wiki-local/versions/`, and this file on every file add, rename, or removal.

---

## Root & Documentation Files

| Path | Purpose | Deps | Wiki Link |
| :--- | :--- | :--- | :--- |
| `README.md` | Non-technical plain-English overview, everyday usage guide, and quickstart. | None | [index.md](wiki-local/index.md) |
| `AGENTS.md` | Deep technical reference and agent contract (hard invariants, CLI/MCP specs, 26-tool catalog, security guards, suite integration). | None | [spec-project.md](wiki-local/spec-project.md) |
| `CHANGELOG.md` | Release changelog summarizing v0.1.0 features, Velum v0.3.6 alignment, and adversarial QA hardening. | None | [v0.2.11.md](wiki-local/versions/v0.2.11.md) |
| `COMPLETE_PROJECT_DOCUMENTATION.md` | Master file inventory and modularity contract (`<500` LOC, 1 primary type per file). | None | [index.md](wiki-local/index.md) |
| `LLM_Development.md` | Append-only chronological development log and phase table. | None | [v0.2.0.md](wiki-local/versions/v0.2.0.md) |
| `wiki-local/spec-project.md` | Phase 0.0 engineering spec: embedded catalog, `PATH` + user-local probing & shadow detection, atomic `O_CREAT\|O_EXCL` baseline manager, SecOps/SPDX MD+CSV audit, TTY-only provisioner, CLI/MCP contracts, acceptance criteria. | None | [spec-project.md](wiki-local/spec-project.md) |
| `wiki-local/index.md` | Mermaid `flowchart TD` architecture tree and wiki navigation hub. | None | [index.md](wiki-local/index.md) |
| `wiki-local/glossary.md` | First-principles glossary of toolchain provisioning, greenfield/brownfield fencing, SPDX, and suite terms. | None | [glossary.md](wiki-local/glossary.md) |
| `wiki-local/libraries-internal.md` | `<500` LOC internal module breakdown and embedded `Velum v0.3.6` core subset. | None | [libraries-internal.md](wiki-local/libraries-internal.md) |
| `wiki-local/libraries-external.md` | Zero external Rust crate policy + verified native package managers & probed offline developer CLIs. | None | [libraries-external.md](wiki-local/libraries-external.md) |
| `wiki-local/funcs-probe.md` | First-principles module reference for `catalog`, `ecosystems`, `probe`, and `ready`. | None | [funcs-probe.md](wiki-local/funcs-probe.md) |
| `wiki-local/funcs-baseline-audit-provision.md` | First-principles module reference for `baseline_templates`, `baseline`, `audit`, `provision`, `cli`, and `mcp`. | None | [funcs-baseline-audit-provision.md](wiki-local/funcs-baseline-audit-provision.md) |
| `wiki-local/funcs-preflight.md` | First-principles module reference for `preflight_exec`, `preflight_opts`, `preflight_plan`, `preflight_report`, and `preflight`. | None | [funcs-preflight.md](wiki-local/funcs-preflight.md) |
| `wiki-local/todo-wiki.md` | Phased implementation and verification checklist. | None | [todo-wiki.md](wiki-local/todo-wiki.md) |
| `wiki-local/versions/v0.1.0.md` | Initial Phase 0.0 specification log. | None | [v0.1.0.md](wiki-local/versions/v0.1.0.md) |
| `wiki-local/versions/v0.2.0.md` | Phase 1–3 implementation release log (LOC, test counts, embed-check stamp). | None | [v0.2.0.md](wiki-local/versions/v0.2.0.md) |
| `wiki-local/versions/v0.2.1.md` | Pass #1 Adversarial QA remediation log (`F1–F2`). | None | [v0.2.1.md](wiki-local/versions/v0.2.1.md) |
| `wiki-local/versions/v0.2.3.md` | Embedded `Velum v0.3.1` core subset sync log. | None | [v0.2.3.md](wiki-local/versions/v0.2.3.md) |
| `wiki-local/versions/v0.2.4.md` | Meta-Adversarial Review #1 remediation log (`MR1-22`). | None | [v0.2.4.md](wiki-local/versions/v0.2.4.md) |
| `wiki-local/versions/v0.2.5.md` | Embedded `Velum v0.3.2` core subset sync log. | None | [v0.2.5.md](wiki-local/versions/v0.2.5.md) |
| `wiki-local/versions/v0.2.6.md` | Pass #2 Adversarial QA remediation log (`F-P2-1`..`F-P2-6`). | None | [v0.2.6.md](wiki-local/versions/v0.2.6.md) |
| `wiki-local/versions/v0.2.7.md` | Embedded `Velum v0.3.3` core subset sync log. | None | [v0.2.7.md](wiki-local/versions/v0.2.7.md) |
| `wiki-local/versions/v0.2.8.md` | Combined Suite #1 remediation log (`C1-RT-4`: trusted OS `git_exec`, case-insensitive `GIT_*` scrub, `-c core.fsmonitor=false`, `.cmd`/`.bat` refusal). | None | [v0.2.8.md](wiki-local/versions/v0.2.8.md) |
| `wiki-local/versions/v0.2.9.md` | Embedded `Velum v0.3.4` core subset sync log (`compact.rs`, `fence.rs`, `git_union.rs`, `root.rs`). | None | [v0.2.9.md](wiki-local/versions/v0.2.9.md) |
| `wiki-local/versions/v0.2.10.md` | Embedded `Velum v0.3.5` core subset sync (`git_config.rs`, `git_union.rs`, `mcp.rs`, `mcp_dispatch.rs`, `os_tools.rs`, `os_tools_resolve.rs`) + `C2-E2E-1` local-first `core.autocrlf` in `git_exec.rs`. | None | [v0.2.10.md](wiki-local/versions/v0.2.10.md) |
| `wiki-local/versions/v0.2.11.md` | Embedded `Velum v0.3.6` core subset sync (`git_config.rs` `MR2-S-15` BOM/bare-boolean/worktreeConfig/pre-canonicalization symlink hardening). | None | [v0.2.11.md](wiki-local/versions/v0.2.11.md) |
| `wiki-local/versions/v0.2.12.md` | `ast-grep` / OS `sg` collision guard log (`is_system_os_sg_path`, `is_unrelated_sg_probe`). | None | [v0.2.12.md](wiki-local/versions/v0.2.12.md) |
| `wiki-local/versions/v0.3.0.md` | `fabrica preflight` local cross-OS CI checker (Phase 1A) implementation and verification log. | None | [v0.3.0.md](wiki-local/versions/v0.3.0.md) |

---

## Workspace Root & Build Files

| Path | Purpose | Deps | Wiki Link |
| :--- | :--- | :--- | :--- |
| `Cargo.toml` | Single-crate package `fabrica` (`edition = "2021"`, empty dep tables, binaries `fabrica` and `fabrica-mcp`). | `std` only | [libraries-external.md](wiki-local/libraries-external.md) |
| `Cargo.lock` | Locked manifest containing strictly `1` package (`fabrica`). | `Cargo.toml` | [libraries-external.md](wiki-local/libraries-external.md) |
| `rust-toolchain.toml` | Pins Rust `1.83.0` toolchain. | None | [spec-project.md](wiki-local/spec-project.md) |
| `.github/workflows/ci.yml` | 3-OS (`ubuntu-latest`, `macos-latest`, `windows-latest`) GitHub Actions CI running `fmt`, `clippy -D warnings`, `test --locked`, and `build --release --locked` on Rust `1.83.0`. | None | [spec-project.md](wiki-local/spec-project.md) |
| `.gitignore` | Ignores `/target/`, `.fabrica/`, and scratch artifacts. | None | [spec-project.md](wiki-local/spec-project.md) |
| `LICENSE` | MIT licence text. | None | [spec-project.md](wiki-local/spec-project.md) |

---

## Rust Source Modules (`src/`, Strictly `<500` Exec LOC & 1 Primary Type Per File)

| Path | Purpose | Deps | Wiki Link |
| :--- | :--- | :--- | :--- |
| `src/lib.rs` | Crate root enforcing `#![forbid(unsafe_code)]` and exporting domain modules (19 exec LOC). | `std`, internal modules | [libraries-internal.md](wiki-local/libraries-internal.md) |
| `src/main.rs` | Thin entrypoint for the `fabrica` CLI binary (5 exec LOC). | `std`, `cli` | [libraries-internal.md](wiki-local/libraries-internal.md) |
| `src/bin/fabrica-mcp.rs` | Thin entrypoint for the strictly read-only `fabrica-mcp` stdio MCP server supporting `--help`/`--version` and rejecting unknown CLI args with exit `2` (38 exec LOC). | `std`, `mcp`, `velum::mcp` | [libraries-internal.md](wiki-local/libraries-internal.md) |
| `src/catalog.toml` | Compiled-in declarative TOML catalog of 26 offline developer CLIs across 10 ecosystems, verified native package channels, SPDX licenses, and mandatory offline/no-telemetry flags. | None (`include_str!`) | [funcs-probe.md](wiki-local/funcs-probe.md) |
| `src/catalog.rs` | `ToolCatalog` — parses and validates `catalog.toml`, enforces zero pipe-to-shell recipes, `npm --ignore-scripts`, `cargo install --locked`, `winget --exact --id`, and host-aware native channel selection (330 exec LOC). | `std`, `velum::toml` | [funcs-probe.md](wiki-local/funcs-probe.md) |
| `src/path_guard.rs` | `PathGuard` — shared canonical root containment (`is_within_root`), Windows device-prefix & reserved DOS device checks, NTFS `.git`/`.sigillum` alias detection, untrusted probe binary & OS `sg` collision guards, and safe contained report output path preparation (393 exec LOC). | `std`, `velum::root` | [funcs-probe.md](wiki-local/funcs-probe.md) |
| `src/ecosystems.rs` | `RepoEcosystems` — shared `resolve_project_root` (`$HOME`/root refusal) and 10-ecosystem manifest classifier over hardened Law G4 `git_exec` propagating `skipped_file_count`/`skipped_entries`/`symlink_escapes`, inspecting staged `120000` symlinks, and failing closed on corrupt `.git/index` (340 exec LOC). | `std`, `catalog`, `git_exec`, `path_guard`, `velum::git_union`, `velum::root` | [funcs-probe.md](wiki-local/funcs-probe.md) |
| `src/git_exec.rs` | `GitExec` — trusted OS `git.exe` resolver (fixed system paths, never `.cmd`/`.bat` from `PATH`), case-insensitive `GIT_*` env scrubber, `GIT_CONFIG_NOSYSTEM=1` + `GIT_CONFIG_GLOBAL=NUL`/`/dev/null` + `-c core.fsmonitor=false` + local-first Windows `core.autocrlf` preservation (`windows_system_autocrlf_arg`), hardened version-probe runner, and Law G4 file-union collector (`484` exec LOC). | `std`, `velum::git_union`, `velum::os_tools`, `velum::root` | [funcs-probe.md](wiki-local/funcs-probe.md) |
| `src/probe.rs` | `ToolchainProber` — dual-scope `PATH` + user-local bin directory scanner, Windows executable-extension filter (`.exe`/`.cmd`/`.bat`/`.com`), per-binary-name canonical-dedup `PATH` shadowing detector, OS `sg` collision guard, broken-symlink safety, hardened `git` version probing via `git_exec`, bounded `wait_ms` version probing, symlink skip propagation, and 5-state `ToolLedgerState` builder (498 exec LOC). | `std`, `catalog`, `ecosystems`, `git_exec`, `path_guard`, `velum::os_tools`, `velum::json`, `velum::root` | [funcs-probe.md](wiki-local/funcs-probe.md) |
| `src/baseline_templates.rs` | `BaselinePack` — compiled-in starter templates (`.clang-format` fenced strictly to C/C++/HLSL/GLSL, `.clang-tidy`, `Directory.Build.props`, starter `tools/ast-grep/` anti-smuggling rule packs, `!ENABLE_SANITIZERS`/Miri allocator guard templates) (171 exec LOC). | `std`, `catalog`, `ecosystems` | [funcs-baseline-audit-provision.md](wiki-local/funcs-baseline-audit-provision.md) |
| `src/baseline.rs` | `BaselineManager` — greenfield/brownfield baseline checker and atomic non-clobbering publisher writing full bytes to a unique sibling temp file + `fs::hard_link` (preventing concurrent 0-byte torn reads) with symlink/escape refusal and SHA-256 verification (336 exec LOC). | `std`, `baseline_templates`, `ecosystems`, `velum::crypto`, `velum::json`, `velum::root` | [funcs-baseline-audit-provision.md](wiki-local/funcs-baseline-audit-provision.md) |
| `src/audit.rs` | `SecOpsAuditor` — emits exact 1-to-1 row-parity SecOps + SPDX Markdown report (multi-backtick `project_root` fencing, HTML/MD cell escaping, skipped-file reporting) and OWASP formula-neutralized RFC 4180 CSV sidecar, plus strictly `project_root`-contained safe report writer via `path_guard` (441 exec LOC). | `std`, `ecosystems`, `probe`, `velum::json`, `velum::root` | [funcs-baseline-audit-provision.md](wiki-local/funcs-baseline-audit-provision.md) |
| `src/provision.rs` | `InteractiveProvisioner` — strictly interactive-TTY human CLI gate refusing agent & subagent env vars (`CLAUDECODE`, `CLAUDE_CODE_*`, `ANTIGRAVITY_*`, `LEGATUS_*`, `MEM_HARNESS_SUBAGENT`, `HARNESS_SUBAGENT`, `SWARM_WORKER`, non-`"0"`/`"false"` `MEM_HARNESS`), pre/post clean tracked worktree check via `git_exec`, host-aware verified native installers (`npm_config_ignore_scripts=true`, zero pipe-to-shell), and shim isolation (434 exec LOC). | `std`, `catalog`, `ecosystems`, `git_exec`, `velum::os_tools`, `velum::root` | [funcs-baseline-audit-provision.md](wiki-local/funcs-baseline-audit-provision.md) |
| `src/preflight_exec.rs` | `PreflightExec` — bounded-deadline `cwd` subprocess runner (`env_clear`, `CARGO_INCREMENTAL=0`, `RUSTUP_AUTO_INSTALL=0`), RAII `CleanHomeGuard`, process-tree termination, and trusted `System32\wsl.exe` / UTF-16LE helpers (454 exec LOC). | `std`, `velum::crypto`, `velum::os_tools`, `velum::root` | [funcs-preflight.md](wiki-local/funcs-preflight.md) |
| `src/preflight_opts.rs` | `PreflightOptions` — CLI preflight flag parser and strictly read-only MCP schema + arg validator (`additionalProperties: false`, static `fmt`/`clippy`/`embed` checks only) (400 exec LOC). | `std`, `velum::json` | [funcs-preflight.md](wiki-local/funcs-preflight.md) |
| `src/preflight_plan.rs` | `PreflightPlan` — single-repo and `--workspace-dir` discovery with `$HOME`/root refusal, `PathGuard` containment, `rust-toolchain.toml` + `rustup`/system-`rustc` probing (Arch Linux support, zero silent downloads), 3-OS target matrix, and auto-detected Velum `EmbedMode` (474 exec LOC). | `std`, `ecosystems`, `path_guard`, `preflight_exec`, `preflight_opts`, `velum::os_tools`, `velum::root`, `velum::toml` | [funcs-preflight.md](wiki-local/funcs-preflight.md) |
| `src/preflight_report.rs` | `PreflightReport` — 5-state `ToolLedgerState` summary aggregation, `failures[]`-first compact JSON shaper (`<= 4 KiB` CLI / `<= 2 KiB` MCP), table formatter, and clippy/rustfmt/WSL diagnostic classifiers (283 exec LOC). | `std`, `preflight_plan`, `probe`, `velum::compact`, `velum::json`, `velum::os_tools` | [funcs-preflight.md](wiki-local/funcs-preflight.md) |
| `src/preflight.rs` | `PreflightRunner` — bounded sequential/parallel executor running `fmt`, 3-OS cross-target `clippy -D warnings`, auto-detected `embed`, `--clean-home` host `test`, and optional Windows `--wsl` (481 exec LOC). | `std`, `preflight_exec`, `preflight_opts`, `preflight_plan`, `preflight_report`, `velum::json`, `velum::os_tools`, `velum::root` | [funcs-preflight.md](wiki-local/funcs-preflight.md) |
| `src/ready.rs` | `ReadyProbe` — computes 5-state `HealthState` (`READY \| READY_EMPTY \| ERROR`), detected ecosystem summary, and symlink skip accounting via `velum::health::ReadyEnvelope` (123 exec LOC). | `std`, `catalog`, `ecosystems`, `velum::health`, `velum::json`, `velum::root` | [funcs-probe.md](wiki-local/funcs-probe.md) |
| `src/cli.rs` | `CliRunner` — parses flags and dispatches `ready`, `probe`, `audit`, `baseline`, `provision`, and `preflight` with compact response shaping (441 exec LOC). | `std`, domain modules, `velum::compact`, `velum::json` | [funcs-baseline-audit-provision.md](wiki-local/funcs-baseline-audit-provision.md) |
| `src/mcp.rs` | `FabricaMcpHandler` — strictly read-only MCP tool handler exposing `fabrica_ready`, `fabrica_probe`, `fabrica_audit`, and `fabrica_preflight` (physically omitting `provision` and `baseline`) and enforcing `additionalProperties: false` per tool (302 exec LOC). | `std`, domain modules, `velum::mcp`, `velum::compact`, `velum::json` | [funcs-baseline-audit-provision.md](wiki-local/funcs-baseline-audit-provision.md) |
| `src/velum/mod.rs` | Valid subset `Velum v0.3.6` manifest (`#![allow(dead_code)]` + `pub mod ...;` only; passes `velum embed-check`). | `std`, `velum/*` | [libraries-internal.md](wiki-local/libraries-internal.md) |
| `src/velum/{compact,crypto,fence,git_config,git_union,health,json,json_parse,mcp,mcp_dispatch,os_tools,os_tools_resolve,root,stamp,toml,toml_parse,toml_scalar,unicode,unicode_nfkc,unicode_tables}.rs` | Verbatim embedded `Velum v0.3.6` core subset (20 leaf files + `mod.rs` = 21 files), verified against `Velum/conformance/core-stamps.txt` (`stamp=f8701c45ce0428659fbf676291149477a16466c2f4e7cb69fb06640161d6f274`). | `std`, `super::*` | [libraries-internal.md](wiki-local/libraries-internal.md) |

---

## Test Suites (`tests/`)

| Path | Purpose | Deps | Wiki Link |
| :--- | :--- | :--- | :--- |
| `tests/zero_deps.rs` | Enforces empty dependency tables in `Cargo.toml`, `Cargo.lock` package count == `1`, `#![forbid(unsafe_code)]`, `<500` exec LOC per `src/` file, and zero `// TODO`. | `std`, `fabrica::velum::toml` | [libraries-external.md](wiki-local/libraries-external.md) |
| `tests/velum_copy.rs` | Verifies per-file LF-normalized SHA-256 parity of all 20 verbatim `src/velum/` leaf files + `mod.rs` against `Velum v0.3.6`. | `std`, `fabrica::velum::crypto` | [libraries-internal.md](wiki-local/libraries-internal.md) |
| `tests/probe_and_shadow.rs` | Verifies all 10 ecosystem manifest detectors (including untracked files in git via Law G4), `PATH` + user-local bin probing, `PATH` shadowing detection & canonical dedup, honest `NOT_INSTALLED`/`UNSUPPORTED_ENV`, and bounded `wait_ms` timeout/exhaustion. | `std`, `fabrica` | [funcs-probe.md](wiki-local/funcs-probe.md) |
| `tests/baseline_non_clobber.rs` | Verifies atomic `create_new(true)` greenfield creation, SHA-256 unchanged on brownfield `.clang-format`/`Directory.Build.props`, concurrent multi-thread `O_CREAT\|O_EXCL` race safety, `.clang-format` fence excluding WGSL/WESL/Godot, parent collision & symlink refusal. | `std`, `fabrica` | [funcs-baseline-audit-provision.md](wiki-local/funcs-baseline-audit-provision.md) |
| `tests/audit_and_provision.rs` | Verifies RFC 4180 CSV validity + exact 1-to-1 row parity vs Markdown audit, copyleft CLI posture & offline flags, path-escape refusal, zero pipe-to-shell catalog invariant, and `provision` refusal in agent env (`CLAUDECODE`, `CLAUDE_CODE_*`, `ANTIGRAVITY_*`, `MEM_HARNESS=1`), non-TTY, or dirty tracked worktree. | `std`, `fabrica` | [funcs-baseline-audit-provision.md](wiki-local/funcs-baseline-audit-provision.md) |
| `tests/conventions_and_mcp.rs` | Verifies all 4 Shared Standalone Conventions (`$HOME`/root refusal across CLI+MCP, nested subdir `.git` root discovery, compact `<= 2 KiB` default + `verbose: true`, 5-state `HealthState`) and strictly read-only `fabrica-mcp` live stdio smoke test. | `std`, `fabrica` | [funcs-baseline-audit-provision.md](wiki-local/funcs-baseline-audit-provision.md) |
| `tests/mr1_regressions.rs` | Meta-Adversarial Review #1 (`MR1-22`) regressions: verifies `--out-md`/`--out-csv` refusal of `.sigillum` internals (including NTFS trailing-dot/space and case aliases), all Windows reserved DOS device names (`CON`, `PRN`, `AUX`, `NUL`, `COM1..9`, `LPT1..9`, `CONIN$`, `CONOUT$`, `CLOCK$`), and device prefixes (`\\?\`, `\\.\`, `//?/`, `//./`, `\??\`). | `std`, `fabrica` | [v0.2.4.md](wiki-local/versions/v0.2.4.md) |
| `tests/qa_pass2_regressions.rs` | Pass #2 Adversarial QA regressions (`F-P2-1`..`F-P2-6`): OWASP CSV formula neutralization & Markdown/HTML/backtick escaping, `git_union` + staged `120000` symlink skip propagation & corrupt `.git/index` fail-closed, subagent env refusal in `provision`, 4-process concurrent `baseline --apply-missing` zero torn-read test, `fabrica-mcp` unknown arg exit `2`, and `additionalProperties: false` enforcement. | `std`, `fabrica` | [v0.2.6.md](wiki-local/versions/v0.2.6.md) |
| `tests/c1_regressions.rs` | Combined Suite #1 regression suite (`C1-RT-4`: `GIT_CONFIG_COUNT` -> `core.fsmonitor` and poisoned `PATH` `git.cmd`/`git.bat` non-execution across `ready`, `probe`, `audit`, `baseline`, and `provision`). | `std`, `fabrica` | [v0.2.8.md](wiki-local/versions/v0.2.8.md) |
| `tests/preflight.rs` | Integration and unit test suite for `fabrica preflight` and read-only MCP `fabrica_preflight` (`fmt` drift, macOS-only `#[cfg]` cross-target detection, `--clean-home` isolation & RAII cleanup, missing target `NOT_INSTALLED` + `--strict-targets`, `--workspace-dir` discovery + `--repos` validation + `$HOME` refusal, MCP schema/policy gates, Velum embed detection, and WSL handling). | `std`, `fabrica` | [funcs-preflight.md](wiki-local/funcs-preflight.md) |
