# Fabrica

**Inspect which offline developer tools are installed, add missing starter configs without ever overwriting existing ones, and export a license/security audit.**

> **Status (`v0.2.0`):** Complete, pure-`std` Rust (`fabrica` CLI + `fabrica-mcp` read-only stdio server), `#![forbid(unsafe_code)]`, zero external crates, verified against `Velum v0.3.6`. See [COMPLETE_PROJECT_DOCUMENTATION.md](COMPLETE_PROJECT_DOCUMENTATION.md) and [wiki-local/spec-project.md](wiki-local/spec-project.md).

---

## What It Does (Plain English)

Think of **Fabrica** (*Latin: "workshop / armory"*) as a **disciplined toolroom quartermaster that checks your bench, lays down missing safety fixtures without touching your existing setup, and hands you a clean inventory**:

- **Zero silent installs & zero `curl | sh`:** `fabrica probe --json` gives developers and AI assistants an honest 5-state list of installed compilers, linters, and scanners without installing anything behind your back. Actual installs (`fabrica provision`) run **only** when a human invokes them in an interactive terminal using verified package managers (`winget`, `scoop`, `apt`, `dnf`, `pacman`, `brew`, `cargo install --locked`, `uv`, `go install`).
- **Safe starter configs for new repos, zero clobbering on existing repos:** `fabrica baseline --apply-missing` writes missing starter configs (`.clang-format`, `.clang-tidy`, `Directory.Build.props`, `ast-grep` rules, sanitizer allocator guards) using OS-atomic non-overwrite creation—existing files can never be overwritten.
- **Spots `PATH` shadowing before it bites you:** Scans both `PATH` and user-local bin folders (`~/.local/bin`, `~/.bin`, `~/.cargo/bin`, Python `Scripts`) and flags duplicate executables so a stale shim can't silently hijack a build.
- **Matching Markdown + CSV compliance reports:** `fabrica audit` generates a 1-to-1 Markdown table and RFC 4180 CSV listing versions, install channels, SPDX licenses, offline/no-telemetry flags, and shadowing warnings.

### Common Workflows

- **Check what's installed for a repo:** `fabrica probe --json` detects languages (`Cargo.toml`, `CMakeLists.txt`, `go.mod`, `*.csproj`, `pyproject.toml`, `package.json`, `Dockerfile`, shaders, Terraform) and checks every matching offline tool.
- **Export a security/license audit:** `fabrica audit --out-md reports/secops.md --out-csv reports/secops.csv`
- **Add missing starter configs safely:** `fabrica baseline --check` to preview, then `fabrica baseline --apply-missing` to create only missing files.
- **Install missing tools interactively (human terminal only):** `fabrica provision` on a clean git worktree.

### Install from Source

Requires Rust `1.83+` (zero external dependencies):

```sh
git clone https://github.com/IronAdamant/Fabrica && cd Fabrica
cargo install --path . --locked   # installs `fabrica` and `fabrica-mcp`
fabrica ready --json
```

> Everything below this line is the **Technical Reference**.

---

## Technical Quickstart

### CLI Commands

```sh
# Readiness probe (5-state HealthState + catalog/host probe summary)
fabrica ready --json

# Read-only ecosystem detection, PATH + user-local bin probing, shadow detection
fabrica probe --json

# Generate 1-to-1 SecOps + SPDX Markdown report and RFC 4180 CSV sidecar
fabrica audit --out-md secops-audit.md --out-csv secops-audit.csv --json

# Check or apply missing greenfield baselines (atomic create_new; never overwrites brownfield)
fabrica baseline --check --json
fabrica baseline --apply-missing --json

# Interactive-TTY human-only toolchain provisioner (hard-refuses agent sessions)
fabrica provision
```

### Read-Only MCP Server (`fabrica-mcp`)

`fabrica-mcp` speaks newline-delimited JSON-RPC 2.0 over stdio (`velum::mcp`) under strict `Access::ReadOnly`. Mutating commands (`provision`, `baseline --apply-missing`) are **CLI-only** and are never exposed over MCP:

| MCP Tool | Read-Only | Purpose |
| :--- | :---: | :--- |
| `fabrica_ready` | Yes | Reports 5-state `HealthState` and embedded catalog/prober health. |
| `fabrica_probe` | Yes | Detects repo ecosystems, probes `PATH` + user-local bin dirs, detects `PATH` shadowing, and returns 5-state `tool_ledger`. |
| `fabrica_audit` | Yes | Computes live SecOps + SPDX compliance inventory (with 1-to-1 Markdown & RFC 4180 CSV serialization in response; never mutates repo files over MCP). |

### Exit Codes

- `0` — Probe/audit clean, baselines applied or checked, provision completed, ready, or help displayed.
- `1` — Non-interactive/agent-session refusal on `provision`, dirty tracked worktree on `provision`, symlink/path-escape refusal, `$HOME` root refusal, or probe/write failure.
- `2` — CLI usage error, invalid UTF-8/TOML/JSON, or I/O error.

---

## Zero-Dependency Guarantee

Fabrica is a strictly **pure-`std` Rust** binary (`rust-toolchain.toml` pinned to `1.83.0`, `edition = "2021"`):

- `[dependencies]`, `[dev-dependencies]`, and `[build-dependencies]` are all **empty**.
- `Cargo.lock` contains strictly **`1` package** (`fabrica`), enforced mechanically by `tests/zero_deps.rs`.
- `#![forbid(unsafe_code)]` at crate root.
- Embedded declarative tool catalog and starter baseline packs are compiled directly into the binary with zero network fetches during `probe`, `audit`, or `baseline`.
- Shared primitives are embedded verbatim from **Velum v0.3.6** into `src/velum/` and cryptographically verified via `velum embed-check src/velum` and `tests/velum_copy.rs`.

---

## Four Shared Standalone Conventions

1. **Per-call `project_root` & `$HOME` Guard:** Every CLI subcommand and MCP tool accepts an optional `project_root`, resolves the nearest `.git` root via `velum::root`, and hard-refuses `$HOME` and filesystem roots unless `allow_home_root: true` is passed.
2. **Compact-by-Default Outputs:** Default JSON payloads stay `<= 2–4 KB` via `velum::compact` with `truncated_count` and `verbose_hint`; pass `--verbose` / `verbose: true` for the complete per-tool inventory.
3. **Honest 5-State Health vs. Verification Ledger:** `fabrica ready --json` separates `HealthState` (`UNINDEXED | INDEXING | READY_EMPTY | READY | ERROR`) from `ToolLedgerState` (`PASS | FAIL | NOT_INSTALLED | UNSUPPORTED_ENV | NOT_RUN`).
4. **Bounded Synchronous `wait_ms`:** All out-of-process CLI `--version` probes execute under bounded deadlines (`wait_ms`, default `5000 ms`, per-probe cap) via `velum::os_tools::run_with_deadline` so broken or hung shims on `PATH` never wedge `probe` or `audit`.

---

## Standalone Usage vs. Mem-Harness Integration

- **100% Standalone:** Use `fabrica` in any repository or workstation to audit offline developer tools, verify SPDX/SecOps posture, initialize greenfield starter configs safely, or interactively provision tools — zero dependency on `Mem-Harness`.
- **Optional Mem-Harness Suite Integration (Backend `#18`):**
  - **Mem-Harness:** Discovers `fabrica` / `fabrica-mcp` lazily under read-only capability `toolchain-provisioner-audit` to expose uniform `tool_ledger` status across workstations.
  - **Chisel (`RunnerGate`):** `fabrica baseline --apply-missing` provisions the starter `ast-grep` anti-smuggling rule packs (`tools/ast-grep/`) and surfaces offline scanner readiness (`gitleaks`, `trivy`, `rumdl`, `lychee`, `typos`) enforced by `Chisel`.

---

## Documentation Map

- [COMPLETE_PROJECT_DOCUMENTATION.md](COMPLETE_PROJECT_DOCUMENTATION.md) — Full file and module inventory.
- [LLM_Development.md](LLM_Development.md) — Chronological development log and phase tracker.
- [wiki-local/index.md](wiki-local/index.md) — Architecture diagram and complete wiki navigation.
- [wiki-local/spec-project.md](wiki-local/spec-project.md) — Full Phase 0.0 engineering specification.

---

## Licence

MIT.
