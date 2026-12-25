# Fabrica

**Standalone, zero-dependency Rust declarative offline toolchain provisioner, non-clobbering greenfield/brownfield baseline manager, and SecOps/SPDX compliance auditor.**

> **Status (`v0.2.0`):** Pure-`std` Rust implementation, unit/integration test suites, and `Velum v0.3.0` embedded verification are complete. Binaries `fabrica` and `fabrica-mcp` build and install cleanly with zero external dependencies. See [COMPLETE_PROJECT_DOCUMENTATION.md](COMPLETE_PROJECT_DOCUMENTATION.md) and [wiki-local/spec-project.md](wiki-local/spec-project.md).

---

## Why It Matters (Plain English)

Think of **Fabrica** (*Latin: "military workshop / armory"*) like a **disciplined toolroom quartermaster that inspects your bench, lays down missing safety fixtures without ever overwriting existing workshop gear, and hands you a clean compliance ledger**:

- **Zero silent installs & zero pipe-to-shell:** AI coding agents can call `fabrica probe --json` to see an honest 5-state inventory of offline compilers, linters, and scanners — never triggering installs behind your back. Actual installation (`fabrica provision`) runs **strictly** when a human invokes it in an interactive terminal and uses only verified native package channels (`winget --exact --id`, `scoop`, `apt`, `dnf`, `pacman`, `brew`, `cargo install --locked`, `uv tool install`, `go install`) with zero `curl | sh` or `irm | iex`.
- **Greenfield rigor without brownfield destruction:** `fabrica baseline --apply-missing` creates missing starter configs (`.clang-format` fenced strictly to C/C++/HLSL/GLSL, `.clang-tidy`, `Directory.Build.props`, starter `ast-grep` anti-smuggling rule packs, `!ENABLE_SANITIZERS` allocator guards) using OS-atomic `O_CREAT | O_EXCL` (`create_new(true)`). Existing brownfield configs are physically impossible to clobber.
- **Catches `PATH` shadowing & hidden user-local bins:** Probes both `PATH` and user-local bin directories (`~/.local/bin`, `~/.bin`, `~/.cargo/bin`, Python `Scripts`) and flags duplicate shadowed executables before a rogue or stale shim hijacks a build.
- **1-to-1 SecOps & SPDX Compliance Audit:** Generates a live Markdown inventory and matching RFC 4180 CSV sidecar capturing tool version, channel, SPDX license, out-of-process copyleft posture, mandatory offline/no-telemetry flags, and `PATH` shadowing status.

### Everyday Examples

- **Checking which offline tools are installed in a repo:** Run `fabrica probe --json` to detect active ecosystems (`Cargo.toml`, `CMakeLists.txt`, `go.mod`, `*.csproj`, `pyproject.toml`, `package.json`, `Dockerfile`, shaders, Terraform), check `PATH` shadowing, and emit a uniform 5-state `tool_ledger`.
- **Auditing supply-chain & SPDX compliance:** Run `fabrica audit --out-md reports/secops.md --out-csv reports/secops.csv` for a 1-to-1 Markdown + RFC 4180 CSV audit.
- **Bootstrapping missing greenfield baselines safely:** Run `fabrica baseline --check` to preview missing baselines, or `fabrica baseline --apply-missing` to write only missing files atomically without touching existing brownfield configs.
- **Explicitly installing selected tool categories (human terminal only):** Run `fabrica provision` interactively on a clean git worktree.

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

- [COMPLETE_PROJECT_DOCUMENTATION.md](COMPLETE_PROJECT_DOCUMENTATION.md) — Full file and planned module inventory.
- [LLM_Development.md](LLM_Development.md) — Chronological development log and phase tracker.
- [wiki-local/index.md](wiki-local/index.md) — Architecture diagram and complete wiki navigation.
- [wiki-local/spec-project.md](wiki-local/spec-project.md) — Full Phase 0.0 engineering specification.

---

## Licence

MIT.
