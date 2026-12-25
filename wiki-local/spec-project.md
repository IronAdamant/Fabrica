# Fabrica — Project Engineering Specification (Phase 0.0)

> **Project Name:** `Fabrica` (*Latin: "military workshop / armory"*)  
> **Suite Slot:** Standalone Binary + Optional `Mem-Harness` Backend `#18` (`toolchain-provisioner-audit`)  
> **Source Spec:** Idea 2.4 — *Declarative Offline Toolchain Provisioner, Baseline, and SecOps Auditor*  
> **Status:** Phase 0.0 Approved Blueprint (`2026-12-25`) — No code authored yet.

---

## 1. Objective & First-Principles Motivation

High-assurance AI engineering depends on real physical oracles — fatal compiler warnings, static analyzers, sanitizers, secret scanners, and structural AST rules — running **100% locally and offline**. Cross-OS workstation provisioning repeatedly fails in three avoidable ways:

1. **Silent / Unsafe Provisioning:** Auto-install scripts or `curl | sh` / `irm | iex` pipes violate SecOps policy, mutate developer machines without consent, and create unverified supply-chain exposure.
2. **Greenfield vs. Brownfield Collision:** Dropping commit-zero strict configs onto a mature brownfield repo clobbers `.clang-format` or `Directory.Build.props`, swaps host allocators, and causes massive formatting churn or ABI breakage. Conversely, omitting baselines in greenfield repos leaves undefined behavior and silent skips unguarded from commit zero.
3. **Supply-Chain, Shadowing & License Blindness:** Teams lack a reproducible, machine-auditable inventory of installed offline developer CLIs, `PATH`-shadowing conflicts, mandatory offline/no-telemetry flags, and SPDX copyleft-CLI non-propagation boundaries.

---

## 2. Non-Goals & Why Fabrica Must Be Standalone

| Existing Tool | Single-Owner Scope | Why Toolchain Provisioning & SecOps Audit Does NOT Belong There |
| :--- | :--- | :--- |
| `Mem-Harness` | Passive MCP proxy & lifecycle hook router | Embedding a cross-OS package catalog, greenfield baseline copier (`.clang-format`, `.clang-tidy`, `Directory.Build.props`, `ast-grep` rule packs), and SPDX CSV/MD auditor would destroy single-responsibility modularity. |
| `Chisel` | Test impact, risk tiers, suppression & runner gates | Consumes installed `ast-grep` rule packs and offline scanners; does not provision workstation binaries or audit SPDX inventories. |
| `Limes` | Rust code-level TCB Axiom Ledger (`unsafe`, FFI, `Cargo.lock`) | Audits project source code & Cargo dependencies; does not probe host workstation developer CLIs, `PATH` shadowing, or OS package channels. |

**Explicit Non-Goals:**
- Fabrica **never** auto-installs any binary during an agent turn, MCP call, `probe`, `audit`, or `baseline`.
- Fabrica **never** executes pipe-to-shell scripts (`curl | sh`, `wget | sh`, `irm | iex`).
- Fabrica **never** overwrites existing brownfield configuration files.

---

## 3. Architectural & Modularity Invariants

- **Language & Toolchain:** Pure-`std` Rust `1.83.0` (`edition = "2021"`), `#![forbid(unsafe_code)]`.
- **Zero External Dependencies:** `[dependencies]`, `[dev-dependencies]`, and `[build-dependencies]` all empty; `Cargo.lock` contains strictly `1` package (`fabrica`); enforced by `tests/zero_deps.rs`.
- **Extreme Modularity:** Every `.rs` source file stays strictly `<500` executable LOC, defines at most **one primary domain type**, keeps control-flow nesting `<= 50 LOC`, and contains zero unresolved `// TODO` markers.
- **Root Documentation Discipline:** Strictly `README.md`, `COMPLETE_PROJECT_DOCUMENTATION.md`, and `LLM_Development.md` at root; detailed docs live exclusively in `wiki-local/` (Markdown only).

---

## 4. The Four Shared Standalone Conventions

1. **Per-Call `project_root` & `$HOME`/Root Guard (`velum::root`):**
   - Every CLI subcommand (`--project-root <path>`) and MCP tool (`project_root?: string`) resolves the nearest `.git` root (handling linked worktrees and Windows `\\?\`/NTFS paths).
   - Hard-refuses `$HOME` (`USERPROFILE`, `HOME`, `C:\Users\*`, `/Users/*`, `/home/*`) and filesystem roots (`C:\`, `/`) unless explicit `allow_home_root: true` (`--allow-home-root`) is passed.
2. **Compact-by-Default Outputs (`velum::compact`):**
   - Default CLI `--json` and MCP responses stay `<= 2–4 KB` (surfacing detected ecosystems, missing/shadowed tools, and ledger summary counts) with `truncated_count` and `verbose_hint`; pass `--verbose` / `verbose: true` for the complete per-tool array.
3. **Unambiguous 5-State `HealthState` Distinct from `ToolLedgerState` (`velum::health` + `velum::os_tools`):**
   - `fabrica ready --json` and `fabrica_ready` emit `HealthState` (`UNINDEXED | INDEXING | READY_EMPTY | READY | ERROR`) describing Fabrica's own readiness, strictly distinct from `ToolLedgerState` (`PASS | FAIL | NOT_INSTALLED | UNSUPPORTED_ENV | NOT_RUN`) for each probed developer CLI.
4. **Bounded Synchronous `wait_ms`:**
   - All read-only CLI version probes run under bounded per-probe and overall synchronous deadlines (`wait_ms`, default `5000 ms`) via `velum::os_tools::run_with_deadline` so a broken, infinite-waiting, or prompting shim on `PATH` never hangs `probe` or `audit`.

---

## 5. Three Core Subsystems

### 5.1 Embedded Declarative Catalog & Read-Only Prober (`src/catalog.rs`, `src/probe.rs`)
- **Compiled-In Declarative Catalog:** Embedded pure-`std` TOML/static catalog (zero network fetches) defining:
  - **10 Ecosystem Manifest Detectors** (evaluated over Law G4 `velum::git_union` so untracked manifests are never missed):
    1. Rust (`Cargo.toml`)
    2. C / C++ (`CMakeLists.txt`)
    3. Go (`go.mod`)
    4. .NET / C# (`*.csproj`, `*.sln`)
    5. Python (`pyproject.toml`)
    6. PHP (`composer.json`)
    7. Node / JS / TS (`package.json`)
    8. Containers (`Dockerfile`, `*.dockerfile`)
    9. Shaders (`*.wgsl`, `*.hlsl`, `*.glsl`)
    10. Infrastructure (`*.tf`)
  - **Verified Official Channels Only:** `winget --exact --id <id>`, `scoop`, `apt`, `dnf`, `pacman`, `brew`, `cargo install --locked`, `uv tool install`, `go install` (via `sum.golang.org`), and `npm` with mandatory `--ignore-scripts`. A unit test asserts zero catalog entries contain `curl |`, `wget |`, `irm `, `iex`, or shell pipes.
  - **Mandatory Offline / No-Telemetry Flags:** Every security/lint tool carries its verified offline flag profile (including `trivy --offline-scan --skip-db-update --disable-telemetry`, `opengrep --metrics=off`, `lychee --offline`, `golangci-lint --modules-download-mode=readonly`, plus `gitleaks`, `rumdl`, `typos`, `ast-grep`).
  - **SPDX License & Category Metadata:** Exact SPDX identifier (`MIT`, `Apache-2.0`, `BSD-3-Clause`, `MPL-2.0`, `LGPL-2.1`, `GPL-3.0`, etc.) and license category (`permissive | weak_copyleft_cli | strong_copyleft_cli`).
- **Dual-Scope Probing & `PATH` Shadowing Detector (`src/probe.rs`):**
  - Searches **both** every directory in `PATH` **and** standard user-local bin directories (`~/.local/bin`, `~/.bin`, `~/.cargo/bin`, Python user `Scripts`).
  - Collects **all** matching executable paths for each tool (equivalent to `Get-Command -All` / `which -a`), gracefully skipping broken symlinks and unreadable entries without panicking.
  - Flags `path_shadowing: true` with `all_paths: [...]` whenever two or more distinct canonical executables of the same tool name exist across searched directories (or when a shim shadows a host compiler such as `clang`).
  - Emits uniform 5-state `tool_ledger` (`PASS | FAIL | NOT_INSTALLED | UNSUPPORTED_ENV | NOT_RUN`).

### 5.2 Greenfield vs. Brownfield Non-Clobbering Baseline Manager (`src/baseline.rs`, `src/baseline_templates.rs`)
- **Hard Non-Clobbering Atomic Write (`O_CREAT | O_EXCL`):** Every file created by `fabrica baseline --apply-missing` MUST be opened exclusively via `std::fs::OpenOptions::new().write(true).create_new(true)`. If the file already exists (even created concurrently in a race), the OS rejects creation atomically (`ErrorKind::AlreadyExists`), guaranteeing brownfield configurations can **never** be overwritten.
- **Symlink & Escape Guard:** Refuses writing through any symlink component or path escaping `project_root`.
- **Greenfield Baseline Assets:**
  - `.clang-format` — **Strictly fenced to C/C++/HLSL/GLSL repositories only** (never written for WGSL/WESL/Godot repos even if shader files exist).
  - `.clang-tidy` — C/C++ static-analysis baseline.
  - `Directory.Build.props` — .NET deterministic build & analyzer baseline.
  - `tools/ast-grep/` — Starter `sgconfig.yml` and anti-smuggling `ast-grep` rule packs enforced by `Chisel` `RunnerGate`.
  - Sanitizer-gated allocator template (`!ENABLE_SANITIZERS` / Miri disablement guard) so custom allocators disable cleanly under ASan/TSan/UBSan/Miri.
- **Brownfield Behavior:** Existing files are reported as `status: "preserved_brownfield"` with SHA-256 unchanged; emits guidance for diff-scoped zero-new-warnings ratchets on touched crates/packages/TUs only.

### 5.3 SecOps & SPDX Compliance Auditor (`src/audit.rs`)
- Produces a deterministic **1-to-1 row-parity Markdown report AND RFC 4180 CSV sidecar** (same row count, exact same tool order, proper RFC 4180 quoting/doubled-quote escaping).
- Exact columns in both Markdown table and CSV header:
  `tool,stage,version,channel,spdx_license,license_category,offline_flags,path_shadowing,status`
- Markdown report includes an explicit **Out-of-Process CLI Copyleft Non-Propagation Posture** section documenting why invoking `GPL-3.0` / `LGPL-2.1` / `MPL-2.0` developer CLIs out-of-process over pipes/exit codes does not propagate copyleft obligations into compiled project outputs.
- Verifies mandatory offline/no-telemetry flags for all audited scanners.

### 5.4 Interactive-TTY Explicit-Consent Provisioner (`src/provision.rs`)
- **CLI-ONLY** — never exposed over `fabrica-mcp`.
- **Hard Interactive TTY + Anti-Agent Gate:**
  1. Verifies BOTH `stdin` and `stdout` are interactive terminals (`std::io::IsTerminal`).
  2. Hard-refuses execution if ANY agent-session environment variable is present: `CLAUDECODE`, any `CLAUDE_CODE_*`, any `ANTIGRAVITY_*`, or `MEM_HARNESS=1`.
- **Clean Tracked Worktree Pre/Post Gate:** Runs `git --no-optional-locks status --short --untracked-files=no` (with `GIT_OPTIONAL_LOCKS=0`, `GIT_TERMINAL_PROMPT=0`, `Stdio::null()`) **before AND after** provisioning; refuses to start on a dirty tracked tree and fails closed if any installer unexpectedly dirtied tracked files.
- **Explicit Category Selection & Channel Hardening:** Prompts the human operator to select categories, executes verified native channel commands only (`npm_config_ignore_scripts=true`, `--locked` for cargo, `--exact --id` for winget, zero pipe-to-shell), and isolates shims (e.g., `wasm-opt` without shadowing host `clang`).

---

## 6. Exact CLI Contract (`fabrica`)

| Subcommand | Key Flags | Mutates Host/Repo? | Exit Codes |
| :--- | :--- | :---: | :--- |
| `fabrica ready --json` | `--project-root`, `--allow-home-root`, `--verbose` | No | `0` ok, `1` refused, `2` usage/IO |
| `fabrica probe` | `--project-root`, `--allow-home-root`, `--wait-ms`, `--verbose`, `--json` | No (read-only) | `0` ok, `1` refused, `2` usage/IO |
| `fabrica audit` | `--out-md <path>`, `--out-csv <path>`, `--project-root`, `--allow-home-root`, `--wait-ms`, `--verbose`, `--json` | Writes report files only (if `--out-*` given) | `0` ok, `1` path escape / write fail / refused, `2` usage/IO |
| `fabrica baseline` | `--check` OR `--apply-missing`, `--project-root`, `--allow-home-root`, `--verbose`, `--json` | `--apply-missing` writes missing greenfield files ONLY via `create_new(true)` | `0` ok, `1` symlink/escape / read-only FS / refused, `2` usage/IO |
| `fabrica provision` | `--project-root`, `--category <cat>`, `--dry-run` | Interactive TTY only | `0` ok, `1` non-TTY / agent env / dirty worktree / channel fail / refused, `2` usage/IO |

---

## 7. Exact MCP Contract (`fabrica-mcp`)

Transport: newline-delimited JSON-RPC 2.0 over stdio via `velum::mcp` with `Access::ReadOnly` globally enforced.

| MCP Tool | Read-Only | Input Parameters | Purpose |
| :--- | :---: | :--- | :--- |
| `fabrica_ready` | Yes | `project_root?`, `allow_home_root?`, `verbose?` | Reports 5-state `HealthState` and prober readiness. |
| `fabrica_probe` | Yes | `project_root?`, `allow_home_root?`, `wait_ms?`, `verbose?` | Detects ecosystems, probes `PATH` + user-local bin dirs, detects `PATH` shadowing, and returns 5-state `tool_ledger`. |
| `fabrica_audit` | Yes | `project_root?`, `allow_home_root?`, `wait_ms?`, `verbose?` | Returns structured SecOps + SPDX inventory (plus Markdown & RFC 4180 CSV payload text on `verbose: true`; never writes host files over MCP). |

*(`provision` and `baseline --apply-missing` are strictly CLI-only and NEVER registered in `fabrica-mcp`.)*

---

## 8. Exact JSON Schemas

### 8.1 Readiness Envelope (`fabrica ready --json` / `fabrica_ready`)
```json
{
  "schema_version": 1,
  "tool": "fabrica",
  "version": "0.1.0",
  "project_root": "/abs/path/to/repo",
  "ready": true,
  "health": "READY",
  "state": "ready",
  "summary": "Embedded catalog loaded; detected 2 ecosystems (rust, cpp).",
  "fix": null,
  "ecosystems": ["rust", "cpp"]
}
```

### 8.2 Probe Envelope (`fabrica probe --json` / `fabrica_probe`)
```json
{
  "schema_version": 1,
  "tool": "fabrica",
  "project_root": "/abs/path/to/repo",
  "ecosystems": ["rust"],
  "searched_user_dirs": ["~/.local/bin", "~/.bin", "~/.cargo/bin"],
  "shadowed_tools": [
    {
      "tool": "clang",
      "active_path": "/usr/local/bin/clang",
      "all_paths": ["/usr/local/bin/clang", "/usr/bin/clang"]
    }
  ],
  "tool_ledger": [
    {
      "tool": "ast-grep",
      "stage": "lint",
      "status": "NOT_INSTALLED",
      "version": null,
      "active_path": null,
      "path_shadowing": false,
      "offline_flags": ["--config", "tools/ast-grep/sgconfig.yml"],
      "evidence": "not found in PATH or user-local bin dirs"
    }
  ],
  "truncated_count": 0,
  "verbose_hint": null
}
```

### 8.3 Baseline Envelope (`fabrica baseline --check | --apply-missing --json`)
```json
{
  "schema_version": 1,
  "mode": "apply_missing",
  "project_root": "/abs/path/to/repo",
  "files": [
    {
      "path": ".clang-format",
      "status": "preserved_brownfield",
      "sha256": "sha256:<64-hex>",
      "reason": "existing brownfield file untouched (O_CREAT|O_EXCL)"
    },
    {
      "path": "tools/ast-grep/sgconfig.yml",
      "status": "created_greenfield",
      "sha256": "sha256:<64-hex>",
      "reason": "missing greenfield baseline created atomically"
    }
  ]
}
```

### 8.4 RFC 4180 CSV Sidecar Schema (`fabrica audit --out-csv`)
```csv
tool,stage,version,channel,spdx_license,license_category,offline_flags,path_shadowing,status
trivy,secops,0.58.0,winget --exact --id AquaSecurity.Trivy,Apache-2.0,permissive,--offline-scan --skip-db-update --disable-telemetry,false,PASS
gitleaks,secops,,cargo/winget,MIT,permissive,--no-git --redact,false,NOT_INSTALLED
```

---

## 9. Fail-Closed Invariants & Honest Threat Model

1. **Zero Silent Installs:** Agent calls (`fabrica-mcp` or non-TTY CLI) can NEVER install packages or modify host toolchains.
2. **Zero Pipe-to-Shell:** Hard-forbidden in all catalog recipes and enforced by automated catalog tests.
3. **Atomic Non-Clobbering (`create_new(true)`):** Impossible to overwrite an existing brownfield config even under concurrent file-creation races.
4. **Honest Threat Model:**
   - **Stops:** Silent agent workstation installs, pipe-to-shell supply-chain downloads, accidental brownfield config/allocator clobbering, unnoticed `PATH` binary shadowing, and missing offline/no-telemetry flags.
   - **Does NOT stop:** Compromise of an upstream OS package repository itself (mitigated by pinning verified official native channels, `--exact --id`, `--locked`, `sum.golang.org`, and `npm --ignore-scripts`).

---

## 10. Embedded `Velum v0.3.0` Core Subset (`src/velum/`)

Verbatim copy of **19 files** (18 modules + subset `mod.rs`), closed under `super::*` and verified via `velum embed-check src/velum` + `tests/velum_copy.rs`:
- `crypto.rs`, `stamp.rs` — SHA-256 verification of baseline files.
- `json.rs`, `json_parse.rs` — Strict RFC 8259 JSON codecs for CLI/MCP.
- `toml.rs`, `toml_parse.rs`, `toml_scalar.rs` — Pure-`std` TOML 1.0 parser for embedded catalog & repo manifest inspection (`Cargo.toml`, `pyproject.toml`).
- `unicode.rs`, `unicode_nfkc.rs`, `unicode_tables.rs`, `fence.rs` — Required by `mcp_dispatch.rs`.
- `mcp.rs`, `mcp_dispatch.rs` — Strictly `Access::ReadOnly` JSON-RPC 2.0 stdio server.
- `os_tools.rs` — 5-state `ToolLedgerState`, `probe_binary`, bounded-deadline `run_with_deadline`.
- `root.rs`, `git_union.rs`, `health.rs`, `compact.rs` (`Velum v0.3.0`) — Nearest `.git` root + `$HOME` refusal, Law G4 manifest union, 5-state `HealthState`, compact response shaping.

---

## 11. Suite Integration Matrix

| Integration Seam | Direction | Contract |
| :--- | :--- | :--- |
| `Mem-Harness` (Backend `#18`) | Host -> Fabrica | Lazy read-only discovery (`fabrica_ready`, `fabrica_probe`, `fabrica_audit`) supplying uniform workstation `tool_ledger`. |
| `Chisel` (`RunnerGate`) | Fabrica -> Chisel | `baseline --apply-missing` installs starter `tools/ast-grep/` anti-smuggling rule packs and reports offline scanner readiness (`gitleaks`, `trivy`, `rumdl`, `lychee`, `typos`). |
| `Probatio` / Suite | Fabrica -> Suite | Shared 5-state `ToolLedgerState` semantics (`NOT_INSTALLED` vs `UNSUPPORTED_ENV`). |

---

## 12. Verification & Acceptance Criteria

- [ ] Pure `std`-only Rust (`Cargo.lock` has 1 package, 0 external crates; `tests/zero_deps.rs` passes; `#![forbid(unsafe_code)]`).
- [ ] `velum embed-check src/velum` and `tests/velum_copy.rs` pass against `Velum v0.3.0`.
- [ ] Every `.rs` source file stays `<500` executable LOC with 1 primary domain type and zero unresolved TODOs.
- [ ] `baseline --apply-missing` refuses to touch existing `.clang-format` or `Directory.Build.props` (verified by SHA-256 unchanged, even under `O_CREAT|O_EXCL` race), fences `.clang-format` away from WGSL/WESL/Godot, and handles read-only filesystems gracefully.
- [ ] `probe --json` detects both `PATH` and user-local bin dirs, flags `PATH` shadowing when two binaries of the same name exist, ignores broken symlinks without panicking, and reports `NOT_INSTALLED` honestly when absent.
- [ ] `audit` generates valid RFC 4180 CSV with exact 1-to-1 row parity against the Markdown inventory and includes copyleft CLI posture & offline flags.
- [ ] `provision` hard-refuses non-interactive/agent-session environments (`CLAUDECODE`, `CLAUDE_CODE_*`, `ANTIGRAVITY_*`, `MEM_HARNESS=1`) and dirty tracked worktrees; catalog test proves zero pipe-to-shell recipes.
- [ ] `fabrica-mcp` exposes strictly read-only tools (`fabrica_ready`, `fabrica_probe`, `fabrica_audit`) and never exposes `provision` or `baseline --apply-missing`.
- [ ] All 4 Shared Standalone Conventions pass (`$HOME` refusal, compact `<= 2–4 KB`, 5-state `HealthState`, bounded `wait_ms`).
- [ ] `cargo fmt --check`, `cargo clippy --locked --all-targets -- -D warnings`, and `cargo test --locked` pass cleanly.
