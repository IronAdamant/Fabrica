# Fabrica — Agent Contract (`AGENTS.md`)

**Fabrica (`v0.1.0`)** is a standalone, pure-`std`, zero-external-dependency Rust declarative offline toolchain prober, local cross-OS CI preflight checker (`fabrica preflight`), atomic non-clobbering baseline manager (`O_CREAT | O_EXCL` / hard-link), SecOps/SPDX compliance auditor, and interactive-TTY human-only provisioner (**Mem-Harness Backend `#18`**). It ships two binaries: `fabrica` (CLI) and `fabrica-mcp` (strictly read-only stdio JSON-RPC 2.0 MCP server).

Read [README.md](README.md) for the plain-English overview, [COMPLETE_PROJECT_DOCUMENTATION.md](COMPLETE_PROJECT_DOCUMENTATION.md) before any code change, and [wiki-local/spec-project.md](wiki-local/spec-project.md) for the full specification.

---

## Hard Invariants

1. **Zero external dependencies (`tests/zero_deps.rs`):** `[dependencies]`, `[dev-dependencies]`, and `[build-dependencies]` stay empty; `Cargo.lock` contains strictly `1` package (`fabrica`).
2. **Rust toolchain & memory safety:** `rust-toolchain.toml` pins `1.83.0` (`edition = "2021"`). Crate roots and binaries enforce `#![forbid(unsafe_code)]`.
3. **Modularity ceiling (`tests/zero_deps.rs`):** Mechanically enforces `<500` executable LOC per `src/` module, single primary type per file, and zero `// TODO`.
4. **Verbatim embedded core (`tests/velum_copy.rs`, never hand-edit):** `src/velum/` embeds 20 leaf files + `mod.rs` (21 files) verbatim from **Velum v0.3.6**, verified by `velum embed-check src/velum`.
5. **10 ecosystems & 26 cataloged offline CLIs (`src/catalog.toml`, `src/ecosystems.rs`):** Detects `rust`, `c_cpp`, `go`, `dotnet`, `python`, `php`, `node`, `docker`, `shaders`, and `terraform` over hardened Law G4 `velum::git_union` (inspecting staged `120000` symlinks and failing closed on corrupt `.git/index`). Catalog validation forbids pipe-to-shell recipes and enforces `winget --exact --id`, `cargo install --locked`, and `npm --ignore-scripts` (verified package managers: `winget`, `scoop`, `apt-get`, `apt`, `dnf`, `pacman`, `brew`, `cargo`, `uv`, `go`, `npm`).
6. **Untrusted binary probe guard (`src/path_guard.rs`, `src/probe.rs`):** During non-git `--version` probing, refuses binaries inside `project_root`, shared temporary directories (`/tmp`, `/private/tmp`, `/var/tmp`, `/private/var/tmp`), or world-writable directories (`mode & 0o002 != 0`). Deduplicates per binary name via canonical path so distinct aliases (`ast-grep`/`sg`, `python3`/`python`) never false-flag shadowing.
7. **Atomic non-clobbering baselines (`src/baseline.rs`):** Writes full content to a unique sibling temp file and publishes atomically via `fs::hard_link` (preventing concurrent 0-byte torn reads and refusing symlinks/existing files). Existing brownfield configs are never modified.
8. **Human-only interactive TTY `provision` (`src/provision.rs`):** Hard-refuses non-TTY invocations, dirty tracked git worktrees (pre- and post-run), and any AI-agent/sub-agent session environment (`CLAUDECODE`, `CLAUDE_CODE_*`, `ANTIGRAVITY_*`, `AGY_*`, `MEM_HARNESS` != `0`/`false`, `MEM_HARNESS_SUBAGENT`, `HARNESS_SUBAGENT`, `LEGATUS_*`, `SWARM_WORKER`, `IS_SUBAGENT`, `SUBAGENT_*`, `AGENT_ROLE`, `AGENT_TIER`, `CODEX_SANDBOX`, `GEMINI_CLI_SUBAGENT`). Sets `npm_config_ignore_scripts=true` and `HOMEBREW_NO_AUTO_UPDATE=1`.
9. **Safe audit exports (`src/audit.rs`, `src/path_guard.rs`):** `--out-md` and `--out-csv` must stay strictly inside `project_root` (refusing `.git`/`.sigillum`, NTFS aliases, Windows DOS devices, device prefixes, ADS, and symlinks), maintain 1-to-1 row parity, escape Markdown/HTML/backticks, and OWASP-neutralize CSV formula cells (`=`, `+`, `-`, `@`, `\t`, `\r`).
10. **Four Shared Standalone Conventions:** Per-call `project_root` + `$HOME`/root refusal, compact default `<= 2 KiB` (`<= 4 KiB` for CLI `preflight`; `--verbose` for full), distinct 5-state `HealthState` vs. `ToolLedgerState`, and bounded `wait_ms` (default `5000 ms` on `probe`/`audit`, `300000 ms` on CLI `preflight`, `60000 ms` / max `120000 ms` on MCP `fabrica_preflight`).
11. **Zero-network local cross-OS CI preflight (`src/preflight*.rs`):** `fabrica preflight` sets `CARGO_INCREMENTAL=0`, `CARGO_TERM_COLOR=never`, and `RUSTUP_AUTO_INSTALL=0`, inspects `rustup toolchain list` before invoking `cargo`/`rustc` so uninstalled `rust-toolchain.toml` channels report honest `NOT_INSTALLED` without silent downloads, supports both `rustup` and Arch Linux `pacman -S rust`, isolates `--clean-home` tests in an ephemeral RAII home directory preserving `CARGO_HOME`/`RUSTUP_HOME`, and supports optional Windows `--wsl` testing via trusted `System32\wsl.exe` with isolated Linux `CARGO_TARGET_DIR`.

---

## CLI Surface (`fabrica`)

```sh
fabrica ready [--project-root PATH] [--allow-home-root] [--verbose] [--json]
fabrica probe [--project-root PATH] [--allow-home-root] [--wait-ms MS] [--verbose] [--json]
fabrica audit [--out-md PATH] [--out-csv PATH] [--project-root PATH] [--allow-home-root] [--wait-ms MS] [--verbose] [--json]
fabrica baseline (--check | --apply-missing) [--project-root PATH] [--allow-home-root] [--verbose] [--json]
fabrica provision [--category NAME]... [--dry-run] [--project-root PATH] [--allow-home-root]
fabrica preflight [--project-root PATH | --workspace-dir PATH] [--repos LIST] [--checks fmt,clippy,embed,test,wsl] [--targets windows,macos,linux] [--clean-home | --no-clean-home] [--wsl] [--wsl-distro NAME] [--strict-targets] [--no-fail-fast] [--jobs 1..4] [--wait-ms MS] [--allow-home-root] [--verbose] [--json]
```

**Exit codes:** `0` = check/probe/audit/baseline/provision/ready/help succeeded (and zero `FAIL`s on `preflight`, plus zero `NOT_INSTALLED` when `--strict-targets` is set); `1` = `preflight` gate failure, agent-session or non-TTY refusal, dirty worktree on `provision`, path-escape/symlink/`$HOME` refusal, or probe/write failure; `2` = CLI usage, UTF-8/TOML/JSON, or I/O error.

---

## MCP Surface (`fabrica-mcp`)

Strictly `Access::ReadOnly` newline-delimited JSON-RPC 2.0 over stdio (`velum::mcp`, `additionalProperties: false` on every tool). Physically omits `provision` and `baseline`. Supports `--help` / `--version`; exits `2` on unknown CLI args.

| Tool | Read-Only | Purpose |
| :--- | :---: | :--- |
| `fabrica_ready` | Yes | Reports 5-state `HealthState`, detected ecosystems, and skipped-file accounting. |
| `fabrica_probe` | Yes | Detects repo ecosystems, probes `PATH` + user-local bin dirs, detects `PATH` shadowing, and returns 5-state `tool_ledger`. |
| `fabrica_audit` | Yes | Computes live 1-to-1 SecOps + SPDX compliance inventory (includes full Markdown & RFC 4180 CSV payload text when `verbose: true`; never writes files over MCP). |
| `fabrica_preflight` | Yes | Runs local static cross-OS preflight checks (`fmt`, 3-OS cross-target `clippy -D warnings`, auto-detected `embed`) within bounded `wait_ms` (`test`/`wsl` are CLI-only and policy-denied). |

---

## Suite Integration

- **Mem-Harness (`default-harness.json`, Backend `#18`):** Launches read-only `fabrica-mcp` with zero external store directory needed.
- **Chisel (`RunnerGate`):** `fabrica baseline --apply-missing` creates starter `tools/ast-grep/` anti-smuggling rule packs and `fabrica probe` reports offline scanner readiness (`gitleaks`, `trivy`, `rumdl`, `lychee`, `typos`).

---

## Acceptance Gates

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo build --release --locked
```
