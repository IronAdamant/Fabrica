# Fabrica — Internal Libraries & Embedded Core

> **Status:** `v0.3.0` Delivered. Every Fabrica Rust source module enforces `#![forbid(unsafe_code)]`, strictly `<500` executable LOC (max `498`), one primary domain type per file, no nesting `>50 LOC`, zero unresolved TODOs, and zero external crates.

---

## 1. Internal Rust Modules (`src/`)

| Module | Primary Domain Type | Exec LOC | Internal Deps | Single Responsibility |
| :--- | :--- | :---: | :--- | :--- |
| `src/lib.rs` | *(crate root)* | `19` | All internal modules | Declares `#![forbid(unsafe_code)]` and public library exports. |
| `src/main.rs` | *(binary entry)* | `5` | `cli` | Runs `fabrica` CLI and maps `ExitCode` (`0`/`1`/`2`). |
| `src/bin/fabrica-mcp.rs` | *(binary entry)* | `38` | `mcp`, `velum::mcp` | Runs strictly read-only `fabrica-mcp` stdio JSON-RPC 2.0 server (`--help`/`--version` supported; rejects unknown CLI args with exit `2`). |
| `src/catalog.toml` | *(declarative asset)* | *(TOML)* | None | Embedded 26-tool declarative catalog across 10 ecosystems, native channels, SPDX licenses, and offline flags. |
| `src/catalog.rs` | `ToolCatalog` | `330` | `velum::toml` | Parses and validates `catalog.toml` via `include_str!`; enforces zero pipe-to-shell, `npm --ignore-scripts`, `cargo install --locked`, `winget --exact --id`, and host-aware `select_recipe`. |
| `src/path_guard.rs` | `PathGuard` | `393` | `velum::root` | Shared canonical root containment (`is_within_root`), Windows device-prefix/DOS-device checks, NTFS `.git`/`.sigillum` alias detection, untrusted probe binary guards, OS `sg` collision guards, and safe contained report output path preparation. |
| `src/ecosystems.rs` | `RepoEcosystems` | `340` | `catalog`, `git_exec`, `path_guard`, `velum::git_union`, `velum::root` | Shared `resolve_project_root` (`$HOME`/root refusal) and 10-ecosystem manifest classifier over hardened Law G4 `git_exec` propagating `skipped_file_count`/`skipped_entries`/`symlink_escapes`, inspecting staged `120000` symlinks, and failing closed on corrupt `.git/index`. |
| `src/git_exec.rs` | `GitExec` | `484` | `velum::git_union`, `velum::os_tools`, `velum::root` | Trusted OS `git.exe` resolver, case-insensitive `GIT_*` scrubber, `-c core.fsmonitor=false`, `GIT_CONFIG_NOSYSTEM=1`/`GIT_CONFIG_GLOBAL=NUL`, local-first Windows `core.autocrlf` preservation (`windows_system_autocrlf_arg`), hardened `git` version-probe runner, and Law G4 file-union collector. |
| `src/probe.rs` | `ToolchainProber` | `498` | `catalog`, `ecosystems`, `git_exec`, `path_guard`, `velum::os_tools`, `velum::json`, `velum::root` | Searches `PATH` + user-local bin dirs, filters Windows executables to `.exe`/`.cmd`/`.bat`/`.com`, detects per-command-name `PATH` shadowing with canonical dedup, skips OS `sg` collisions, delegates hardened version probing to `git_exec`, propagates symlink skip accounting, probes versions under bounded `wait_ms`, and builds 5-state `ToolLedgerState`. |
| `src/baseline_templates.rs` | `BaselinePack` | `171` | `catalog`, `ecosystems` | Holds vetted starter templates (`.clang-format` with C/C++/HLSL/GLSL fence decision, `.clang-tidy`, `Directory.Build.props`, starter `tools/ast-grep/` rule packs, `!ENABLE_SANITIZERS`/Miri allocator guard templates). |
| `src/baseline.rs` | `BaselineManager` | `336` | `baseline_templates`, `ecosystems`, `velum::crypto`, `velum::json`, `velum::root` | Evaluates greenfield vs. brownfield config presence, enforces `.clang-format` fence, rejects symlinks/path escapes, and publishes missing files atomically via full temp write + `fs::hard_link` (eliminating 0-byte torn-read races). |
| `src/audit.rs` | `SecOpsAuditor` | `441` | `ecosystems`, `probe`, `velum::json`, `velum::root` | Generates exact 1-to-1 row-parity SecOps + SPDX Markdown inventory (safe multi-backtick `project_root` fencing, HTML/MD cell escaping, skipped-file accounting) and OWASP formula-neutralized RFC 4180 CSV sidecar, plus strictly `project_root`-contained safe report writer via `path_guard`. |
| `src/provision.rs` | `InteractiveProvisioner` | `434` | `catalog`, `ecosystems`, `git_exec`, `velum::os_tools`, `velum::root` | Enforces interactive TTY check + anti-agent/subagent env refusal (`CLAUDECODE`, `CLAUDE_CODE_*`, `ANTIGRAVITY_*`, `LEGATUS_*`, `MEM_HARNESS_SUBAGENT`, `HARNESS_SUBAGENT`, `SWARM_WORKER`, non-`"0"`/`"false"` `MEM_HARNESS`), pre/post clean tracked worktree check, host-aware verified native package channels, and shim isolation. |
| `src/preflight_exec.rs` | `PreflightExec` | `454` | `velum::crypto`, `velum::os_tools`, `velum::root` | Bounded-deadline `cwd` subprocess runner (`env_clear`, `CARGO_INCREMENTAL=0`, `RUSTUP_AUTO_INSTALL=0`), RAII `CleanHomeGuard`, process-tree kill, and trusted `System32\wsl.exe` / UTF-16LE helpers. |
| `src/preflight_opts.rs` | `PreflightOptions` | `400` | `velum::json` | CLI preflight option parser and strictly read-only MCP schema + arg validator (`additionalProperties: false`, static `fmt`/`clippy`/`embed` checks only). |
| `src/preflight_plan.rs` | `PreflightPlan` | `474` | `ecosystems`, `path_guard`, `preflight_exec`, `preflight_opts`, `velum::os_tools`, `velum::root`, `velum::toml` | Single-repo & `--workspace-dir` discovery, `rust-toolchain.toml` + `rustup`/system-`rustc` probing (Arch Linux support, zero silent downloads), 3-OS target matrix, and auto-detected Velum `EmbedMode`. |
| `src/preflight_report.rs` | `PreflightReport` | `283` | `preflight_plan`, `probe`, `velum::compact`, `velum::json`, `velum::os_tools` | 5-state `ToolLedgerState` summary aggregation, `failures[]`-first compact JSON shaper, table formatter, and clippy/rustfmt/WSL classifiers. |
| `src/preflight.rs` | `PreflightRunner` | `481` | `preflight_exec`, `preflight_opts`, `preflight_plan`, `preflight_report`, `velum::json`, `velum::os_tools`, `velum::root` | Bounded sequential/parallel executor for `fmt`, 3-OS cross-target `clippy -D warnings`, `embed`, `--clean-home` host `test`, and optional Windows `--wsl`. |
| `src/ready.rs` | `ReadyProbe` | `123` | `catalog`, `ecosystems`, `velum::health`, `velum::json`, `velum::root` | Emits 5-state `HealthState` (`READY` / `READY_EMPTY` / `ERROR`), detected ecosystem summary, and symlink skip accounting. |
| `src/cli.rs` | `CliRunner` | `441` | Domain modules, `velum::compact`, `velum::json` | Parses CLI flags and dispatches `ready`, `probe`, `audit`, `baseline`, `provision`, and `preflight` with compact response shaping. |
| `src/mcp.rs` | `FabricaMcpHandler` | `302` | Domain modules, `velum::mcp`, `velum::compact`, `velum::json` | Exposes strictly read-only MCP tools (`fabrica_ready`, `fabrica_probe`, `fabrica_audit`, `fabrica_preflight`), physically omits `provision` and `baseline`, and enforces `additionalProperties: false` per tool. |

---

## 2. Embedded `Velum v0.3.6` Core Subset (`src/velum/`)

Fabrica embeds strictly the minimal transitive `super::*`-closed subset of `Velum/src/velum_core/` (**21 files total**, verified `stamp=f8701c45ce0428659fbf676291149477a16466c2f4e7cb69fb06640161d6f274`):

| Embedded File | Purpose in Fabrica | Direct `super::*` Sibling Deps |
| :--- | :--- | :--- |
| `src/velum/mod.rs` | Valid subset module declarations (`#![allow(dead_code)]`, `pub mod <name>;` only). | Lists the 20 files below |
| `src/velum/crypto.rs` | SHA-256 verification of created/preserved baseline files. | None |
| `src/velum/stamp.rs` | Canonical text stamping helpers. | `crypto.rs` |
| `src/velum/json.rs` | Strict RFC 8259 JSON model/serializer. | `json_parse.rs` |
| `src/velum/json_parse.rs` | Strict RFC 8259 JSON parser. | `json.rs` |
| `src/velum/toml.rs` *(v0.3.3)* | Pure-`std` linear-time TOML 1.0 parser (`MAX_NESTING_DEPTH = 128` capped) for embedded catalog & manifest inspection. | `toml_parse.rs` |
| `src/velum/toml_parse.rs` *(v0.3.3)* | Depth-capped TOML document/table builder. | `toml.rs`, `toml_scalar.rs` |
| `src/velum/toml_scalar.rs` | TOML scalar cursor/lexer. | `toml.rs` |
| `src/velum/unicode.rs` | Invisible-character helpers required by `fence.rs`. | `crypto.rs`, `unicode_nfkc.rs` |
| `src/velum/unicode_nfkc.rs` | Pure-`std` NFKC subset normalization. | `unicode.rs`, `unicode_tables.rs` |
| `src/velum/unicode_tables.rs` | Compact Unicode 15.1.0 tables. | None |
| `src/velum/fence.rs` *(v0.3.4)* | JSON-safe `<stored-data>` (`stored_data`) prompt-injection fencing with automatic prompt-sentinel defanging used by `mcp_dispatch.rs`. | `unicode.rs` |
| `src/velum/mcp.rs` *(v0.3.5)* | MCP protocol types, `Access::ReadOnly` enforcement, and bounded `extract_oversized_id` (`C2-CB-1`). | `json.rs`, `mcp_dispatch.rs` |
| `src/velum/mcp_dispatch.rs` *(v0.3.5)* | Newline-delimited JSON-RPC 2.0 stdio transport (`MAX_LINE_BYTES = 4 MiB`, oversized primitive `"id"` echo, `catch_unwind`). | `fence.rs`, `json.rs`, `mcp.rs` |
| `src/velum/os_tools.rs` *(v0.3.5)* | 5-state `ToolLedgerState`, `probe_binary`, bounded-deadline `run_with_deadline` rejecting `.cmd`/`.bat`/`.com` wrappers for `git`/`ssh-keygen`. | `json.rs`, `os_tools_resolve.rs` |
| `src/velum/os_tools_resolve.rs` *(v0.3.5)* | Trusted OS binary resolution (`resolve_trusted_ssh_keygen`, `resolve_trusted_git`, `resolve_trusted_sibling`, `resolve_command`). | None |
| `src/velum/root.rs` *(v0.3.4)* | Nearest `.git` root discovery, Windows NTFS/verbatim sanitization, exported `is_windows_device_path`, CWD-relative/junction `$HOME`/root hard-refusal, Windows system-root/drive-relative refusal, UTF-8-safe prefix matching, unconditional `\\?\CON`/`CONIN$`/`CONOUT$`/`CLOCK$` refusal. | None |
| `src/velum/git_config.rs` *(v0.3.6)* | Pure-Rust local-first Windows `core.autocrlf` discovery (`windows_system_autocrlf_arg`, `parse_core_autocrlf`) with UTF-8 BOM stripping, bare boolean keys, `extensions.worktreeConfig` + `.git/config.worktree` lookup, pre-canonicalization component-wise symlink/reparse checks, and `64 KiB` guards (`C2-E2E-1`, `MR2-S-15`). | `root.rs` |
| `src/velum/git_union.rs` *(v0.3.5)* | Law G4 exact working-tree file denominator for ecosystem manifest discovery (refuses ancestor junctions & staged `120000` symlinks into `skipped_entries`, resolves trusted OS `git`, scrubs `GIT_*` case-insensitively, passes `-c core.fsmonitor=false`, and preserves Windows system `core.autocrlf` via `git_config.rs`). | `git_config.rs`, `json.rs`, `root.rs` |
| `src/velum/health.rs` *(v0.3.3)* | 5-state `HealthState` (`UNINDEXED..ERROR`) and `ReadyEnvelope`. | `json.rs` |
| `src/velum/compact.rs` *(v0.3.4)* | Recursive proportional compact `<= 2 KiB` response shaper preserving intact metadata and populated nested structures with `truncated_count` & `verbose_hint`. | `json.rs` |

### Cryptographic Verification
- `velum embed-check src/velum` validates every embedded file against `Velum/conformance/core-stamps.txt` (`v0.3.6`).
- `tests/velum_copy.rs` locks all 20 LF-normalized SHA-256 hashes in CI.
