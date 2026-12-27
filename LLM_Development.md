# Fabrica — LLM Development Log

Chronological, append-only engineering record for **Fabrica** (Idea 2.4, Backend `#18`).

---

## Phase Table

| Phase | Status | Scope | Verification Gate |
| :--- | :---: | :--- | :--- |
| **Phase 0.0** | **Complete** | Lock project name (`Fabrica`), root docs (3 files), and `wiki-local/` specification & scaffolding. | Root-only 3 docs, valid Mermaid, 100% Idea 2.4 + 4 Shared Conventions parity audited by `@verifier`. |
| **Phase 1** | **Complete** | Scaffold pure-`std` Cargo crate, embed `Velum v0.3.0` 19-file subset, build embedded declarative `catalog` (`catalog.toml` + `catalog.rs`), `ecosystems`, and read-only `probe` (manifest detector, `PATH` + user-local bin prober, shadow detector, bounded `wait_ms`, 5-state `tool_ledger`). | `zero_deps`, `velum_copy`, `velum embed-check`, `probe_and_shadow` tests green. |
| **Phase 2** | **Complete** | Implement `baseline_templates` and `baseline` using OS-atomic `create_new(true)` (`O_CREAT\|O_EXCL`), `.clang-format` C/C++/HLSL/GLSL fence, starter `tools/ast-grep/` packs, and `!ENABLE_SANITIZERS`/Miri allocator guards. | `baseline_non_clobber` tests green (brownfield SHA-256 unchanged, multi-thread race safe, WGSL/WESL/Godot fenced). |
| **Phase 3** | **Complete** | Implement `audit` (1-to-1 SecOps/SPDX MD + RFC 4180 CSV), TTY-only `provision`, `ready`, `cli`, strictly read-only `mcp` (`fabrica-mcp`), `funcs-*.md` wiki pages, and release build + local install. | `cargo fmt --check`, `cargo clippy --locked --all-targets -j 2 -- -D warnings`, `cargo test --locked -j 2`, `velum embed-check src/velum`, `cargo build --release --locked -j 2`, `cargo install --path . --locked --force -j 2`. |
| **Phase 4** | **Phase 1A Complete** | Add read-only local cross-OS CI checker (`fabrica preflight` CLI + read-only `fabrica_preflight` MCP): `fmt`, 3-OS cross-target `clippy -D warnings`, auto-detected `embed`, `--clean-home` host `test`, and optional Windows `--wsl`. | `cargo fmt --check`, 3-OS cross-target `cargo clippy`, `cargo test --locked`, `velum embed-check src/velum`, `cargo build --release --locked`, and live dogfooding across local repos. |

---

## 2026-12-25 — Phase 0.0: Specification & `wiki-local/` Bootstrap (`v0.1.0`)

- Locked project name **`Fabrica`** (Latin: *"military workshop / armory"*) as standalone Backend `#18` (`toolchain-provisioner-audit`) per user-approved master implementation plan.
- Created strict 3-file root documentation set (`README.md`, `COMPLETE_PROJECT_DOCUMENTATION.md`, `LLM_Development.md`) with zero stray `.md`/`.txt` files.
- Authored complete `wiki-local/` scaffolding (`spec-project.md`, `index.md`, `glossary.md`, `libraries-internal.md`, `libraries-external.md`, `todo-wiki.md`, `versions/v0.1.0.md`).
- Captured every engineering contract from Idea 2.4 and `implementation_plan.md`:
  - Pure-`std`, zero-external-dependency Rust (`Cargo.lock` = 1 package, `#![forbid(unsafe_code)]`, `<500` executable LOC & 1 primary domain type per file).
  - Embedded declarative catalog covering 10 ecosystem manifests, verified native package channels (`winget --exact --id`, `scoop`, `apt`, `dnf`, `pacman`, `brew`, `cargo install --locked`, `uv tool install`, `go install` via `sum.golang.org`, `npm --ignore-scripts`), SPDX licenses, offline/no-telemetry flags, and zero pipe-to-shell enforcement.
  - Read-only `probe` scanning `PATH` + user-local bin dirs (`~/.local/bin`, `~/.bin`, `~/.cargo/bin`, Python `Scripts`) with `PATH` shadowing detection and 5-state `tool_ledger`.
  - Atomic `OpenOptions::new().create_new(true)` (`O_CREAT|O_EXCL`) greenfield/brownfield baseline manager with `.clang-format` fenced strictly to C/C++/HLSL/GLSL, starter `ast-grep` anti-smuggling rule packs, and `!ENABLE_SANITIZERS` allocator templates.
  - 1-to-1 SecOps + SPDX Markdown and RFC 4180 CSV auditor + strictly interactive-TTY human-only `provision` refusing agent env vars and verifying clean tracked worktree before & after.
  - Strictly read-only `fabrica-mcp` (`fabrica_ready`, `fabrica_probe`, `fabrica_audit`) + all 4 Shared Standalone Conventions.
- No `src/` or `Cargo.toml` created yet; ready for Phase 0.0 verification and Phase 1 execution.

---

## 2026-12-25 — Phases 1–3: Full Pure-`std` Implementation, Tests & Install (`v0.2.0`)

- Scaffolded pure-`std` zero-dependency crate `fabrica` (`Cargo.toml`, `Cargo.lock` = 1 package, `rust-toolchain.toml` = `1.83.0`, `.gitignore`, `LICENSE`, `#![forbid(unsafe_code)]`) with binaries `fabrica` and `fabrica-mcp`.
- Embedded the exact 19-file `Velum v0.3.0` core subset verbatim into `src/velum/`, verified via `velum embed-check src/velum` (`OK release=0.3.0 kind=subset files=19 stamp=ee881a18d78677a52880e283121e4dfe550b5881cbdec1f65441eac3b0479ceb`) and `tests/velum_copy.rs`.
- Implemented all domain modules strictly `<500` executable LOC (max 436 exec LOC in `src/probe.rs`) and 1 primary domain type per file:
  - `src/catalog.toml` + `src/catalog.rs` (`ToolCatalog`): 26 offline developer CLIs across 10 ecosystems, verified native channels (`winget --exact --id`, `scoop`, `apt`, `dnf`, `pacman`, `brew`, `cargo install --locked`, `uv tool install`, `go install`, `npm --ignore-scripts`), SPDX licenses & license categories, mandatory offline/no-telemetry flags, and whole-token + substring pipe-to-shell ban.
  - `src/ecosystems.rs` (`RepoEcosystems`): shared `resolve_project_root` (`$HOME`/root refusal via `velum::root`) and 10-ecosystem manifest classifier over Law G4 `velum::git_union` with safe fallback walk.
  - `src/probe.rs` (`ToolchainProber`): dual-scope `PATH` + user-local bin scanner (`~/.local/bin`, `~/.bin`, `~/.cargo/bin`, Python `Scripts`), canonical-dedup `PATH` shadowing detector, broken-symlink safety, bounded `wait_ms` version probing via `velum::os_tools::run_with_deadline`, and 5-state `ToolLedgerState`.
  - `src/baseline_templates.rs` (`BaselinePack`) & `src/baseline.rs` (`BaselineManager`): OS-atomic `OpenOptions::new().write(true).create_new(true)` (`O_CREAT|O_EXCL`) copier, `.clang-format` strict C/C++/HLSL/GLSL fence (never WGSL/WESL/Godot), `.clang-tidy`, `Directory.Build.props`, starter `tools/ast-grep/` anti-smuggling rule packs, `!ENABLE_SANITIZERS` / `not(miri)` allocator guards, symlink/collision refusal, and race-safe parent creation.
  - `src/audit.rs` (`SecOpsAuditor`): deterministic 1-to-1 row-parity Markdown inventory + RFC 4180 CSV sidecar, out-of-process copyleft CLI non-propagation posture, offline flag verification, and path-escape-safe file writer.
  - `src/provision.rs` (`InteractiveProvisioner`): interactive-TTY + anti-agent env gate (`CLAUDECODE`, `CLAUDE_CODE_*`, `ANTIGRAVITY_*`, `MEM_HARNESS=1`), pre/post clean tracked worktree verification (`git --no-optional-locks status --short --untracked-files=no`), explicit operator confirmation, `npm_config_ignore_scripts=true`, and shim isolation.
  - `src/ready.rs` (`ReadyProbe`), `src/cli.rs` (`CliRunner`), `src/mcp.rs` (`FabricaMcpHandler`), `src/main.rs`, `src/bin/fabrica-mcp.rs`: all 4 Shared Standalone Conventions and strictly read-only MCP (`fabrica_ready`, `fabrica_probe`, `fabrica_audit`; physically omitting `provision` and `baseline`).
- Authored 6 integration test suites (`tests/zero_deps.rs`, `tests/velum_copy.rs`, `tests/probe_and_shadow.rs`, `tests/baseline_non_clobber.rs`, `tests/audit_and_provision.rs`, `tests/conventions_and_mcp.rs`) plus inline module unit tests.
- Authored `wiki-local/funcs-probe.md`, `wiki-local/funcs-baseline-audit-provision.md`, and `wiki-local/versions/v0.2.0.md`; refreshed `COMPLETE_PROJECT_DOCUMENTATION.md`, `wiki-local/index.md`, `wiki-local/libraries-internal.md`, `wiki-local/todo-wiki.md`, and `README.md`.

---

## 2026-12-25 — Independent Audit Remediation (`v0.2.1`)

- Addressed all 4 findings from `@verifier-3` independent audit (`#84`):
  1. **Windows executable probing (`src/probe.rs`):** Restricted Windows candidates and `is_executable_file` to Windows executable extensions (`.exe`, `.cmd`, `.bat`, `.com`), eliminating false selection of extensionless POSIX `#!/usr/bin/env sh` shims (e.g., `npm` beside `npm.cmd`).
  2. **Per-binary-name `PATH` shadowing (`src/probe.rs`):** Scoped canonical deduplication and shadow counting per command name inside `spec.binaries`, preventing false positives across distinct alias binaries (`ast-grep` + `sg`, `python3` + `python`) in one clean directory while flagging duplicate same-name binaries across directories.
  3. **Strict `project_root` containment on `audit --out-md` / `--out-csv` (`src/audit.rs`, `src/ecosystems.rs`):** Enforced canonical `is_within_root` containment (shared with `src/baseline.rs`) for both relative and absolute report output paths, rejecting paths escaping `project_root` (including absolute outside-root paths and symlinks/junctions) with exit code `1`.
  4. **Consistent Linux native channels & host-aware selection (`src/catalog.toml`, `src/catalog.rs`, `src/provision.rs`):** Added full `apt`/`dnf`/`pacman` Linux recipes for OS-packaged tools, added `ToolSpec::select_recipe` + `ProvisionEnv::available_managers` (defaulting to live `velum::os_tools::probe_binary` host check) so Ubuntu/Fedora/Arch plans pick the installed package manager consistently, and fixed the `"fabica"` -> `"fabrica"` typo.
- Added regression tests across `tests/probe_and_shadow.rs` and `tests/audit_and_provision.rs` (**62 passed, 0 failed**), rebuilt release, and reinstalled `~/.cargo/bin/{fabrica,fabrica-mcp}`.

---

## 2026-12-25 — Pass #1 Adversarial QA Remediation (`F1–F2`, `v0.2.2`)

- **F1 (`.git/*` clobber refusal on `audit --out-md` / `--out-csv` — `src/audit.rs`):** Hard-refused any audit output target whose raw or canonicalized path contains a `.git` segment (case-insensitive with NTFS trailing dot/space normalization via `trim_end_matches([' ', '.'])` plus canonical path component checks in `ensure_contained_target`, protecting `.git/config`, `.git/HEAD`, `.git/hooks/*`, `.git./config`, `.git /config`, `.git` gitfiles, and submodule `.git` paths) with CLI exit code `1`.
- **F2 (Curated non-secret toolchain env allowlist & `fabrica-mcp` CLI flags — `src/probe.rs`, `src/bin/fabrica-mcp.rs`):** Forwarded non-secret OS/toolchain env vars (`HOME`, `USERPROFILE`, `RUSTUP_HOME`, `CARGO_HOME`, `GOPATH`, `TEMP`, `TMP`, `TMPDIR`, `APPDATA`, `LOCALAPPDATA`, etc.) to `--version` subprocess probes while keeping secrets scrubbed, hardened `wait_ms` deadline arithmetic with `checked_add`, and handled `--help`/`--version` in `fabrica-mcp`.
- Added regression tests across `tests/audit_and_provision.rs`, `tests/probe_and_shadow.rs`, and `tests/conventions_and_mcp.rs` keeping all `src/` and `tests/` files strictly `<500` executable LOC.


---

## 2026-12-25 — Embedded Velum v0.3.1 Sync (`v0.2.3`)

- Synced all 18 verbatim leaf modules in `src/velum/` from `Velum v0.3.1` (`Velum/src/velum_core/`, release stamp `57a963339905385cf60c309ac8cb78658b7616b7dd707e7688bb6998c0c60884`), updating `os_tools.rs`, `root.rs`, and `toml_parse.rs` and pinning `Velum v0.3.1` SHA-256 digests in `tests/velum_copy.rs`.
- Verified `velum embed-check src/velum` (`OK (release=0.3.1 kind=subset files=19 stamp=5713b964673f5108b8794fa907c1e2471cb5c5f8e1db99ef053aac3b7261d3a0)`), `fmt`, `clippy -D warnings`, full tests, release build, and `cargo install --force` SHA-256 parity.

---

## 2026-12-25 — Meta-Adversarial Review #1 Remediation (`MR1-22`, `v0.2.4`)

- **`MR1-22` (P1 — `.sigillum`, Windows reserved DOS devices & device prefixes on `audit --out-md` / `--out-csv` — `src/audit.rs`, `src/ecosystems.rs`):**
  - Added shared path-safety predicates (`has_windows_device_prefix`, `forbidden_internal_dir`, `is_reserved_dos_device_segment`) in `src/ecosystems.rs` (236 exec LOC) and enforced them across `write_report_file`, `extract_contained_rel_segments`, and `ensure_contained_target` in `src/audit.rs` (456 exec LOC).
  - Unconditionally blocks `.sigillum` internals (case-insensitive, stripping ADS and NTFS trailing dots/spaces, covering `.sigillum/spec-lock.manifest`, `.sigillum./allowlist.json`, `.sigillum /foo`, nested `sub/.sigillum/...`, and canonicalized aliases), all Windows reserved DOS device names (`CON`, `PRN`, `AUX`, `NUL`, `COM1..9`, `LPT1..9`, `CONIN$`, `CONOUT$`, `CLOCK$`, with or without extensions/trailing dots/spaces), and Windows device prefixes (`\\?\`, `\\.\`, `//?/`, `//./`, `\??\`, `/??/`).
- Added comprehensive regression tests in `tests/mr1_regressions.rs` (199 exec LOC); all 67 tests pass, `velum embed-check src/velum` passes unchanged, and all non-velum `src/` & `tests/` `.rs` files remain strictly `<500` executable LOC.


---

## 2026-12-25 — Embedded Velum v0.3.2 Sync (`v0.2.5`)

- Synced all 18 verbatim leaf modules in `src/velum/` from `Velum v0.3.2` (`Velum/src/velum_core/`, release stamp `f4ba6d6991d5fd3c5dfd03c58eadefc1dbe36ba3501f7331febb59a34f9cc82a`), updating `git_union.rs` (`MR1-1` in-repo symlink/junction skip tracking) and `root.rs` (`MR1-2` CWD-relative/junction root refusal & unconditional `CONIN$`/`CONOUT$`/`CLOCK$` rejection) and pinning `Velum v0.3.2` SHA-256 digests in `tests/velum_copy.rs`.
- Verified `velum embed-check src/velum` (`OK (release=0.3.2 kind=subset files=19 stamp=c9e1ffa51c281cc336c400e7b2a9431558ddc2fc75c787483e30d4e2f7c6a2a9)`), `fmt`, `clippy -D warnings`, `cargo test --locked -j 2` (**68/68 PASS**), release build & `cargo install --force` SHA-256 parity, and live `CONIN$` refusal under `--allow-home-root`.


---

## 2026-12-25 — Pass #2 Adversarial QA Remediation (`F-P2-1`..`F-P2-6`, `v0.2.6`)

- **`F-P2-1` (P1 — CSV Formula Neutralization & Markdown/HTML Injection Safety — `src/audit.rs`):** Neutralized OWASP formula triggers (`=`, `+`, `-`, `@`, `\t`, `\r`, including after leading spaces and inside RFC 4180 quotes) with leading `'` in `rfc4180_escape`; escaped `\`, `|`, `` ` ``, `[`, `]`, `<`, `>` in `md_escape`; wrapped `project_root` in CommonMark-safe multi-backtick fences via `md_inline_code`.
- **`F-P2-2` (P1 — Symlink Accounting, Staged `120000` Symlinks & Corrupt `.git/index` Fail-Closed — `src/ecosystems.rs`, `src/path_guard.rs`, `src/probe.rs`, `src/ready.rs`, `src/audit.rs`):** Propagated `Velum v0.3.2` `git_union` `skipped_file_count`, `skipped_entries`, and `symlink_escapes` across `RepoEcosystems`, `ProbeReport`, `ReadyReport`, and `AuditReport`; added `git ls-files --stage -z` `120000` symlink inspection; failed closed on corrupt `.git/index` (`SubprocessFailed`/`InvalidRoot`); extracted shared path guards into `src/path_guard.rs` (`242` exec LOC).
- **`F-P2-3` (P1 — Agent/Subagent Env Gate — `src/provision.rs`):** Added case-insensitive `LEGATUS_SUBAGENT`, `LEGATUS_RUN_ID`, `LEGATUS_TIER`, `LEGATUS_ROLE`, `MEM_HARNESS_SUBAGENT`, `HARNESS_SUBAGENT`, `SWARM_WORKER`, and non-`"0"`/`"false"` `MEM_HARNESS` to `detect_agent_session`.
- **`F-P2-4` (P1 — Atomic `baseline --apply-missing` Publication — `src/baseline.rs`):** Wrote full template bytes into a unique sibling temp file and published atomically via `fs::hard_link(&tmp, &target)` (always removing temp on exit), eliminating the 4-process concurrent 0-byte torn-read race.
- **`F-P2-5` & `F-P2-6` (P2 — `fabrica-mcp` CLI & Schema Hardening — `src/bin/fabrica-mcp.rs`, `src/mcp.rs`):** Rejected unknown CLI arguments with exit `2` instead of hanging on stdin, and enforced `additionalProperties: false` per MCP tool returning `InvalidParams`.
- Added `tests/qa_pass2_regressions.rs` (`458` exec LOC); all **74/74 tests** pass, all non-velum `src/` & `tests/` files stay strictly `<500` executable LOC, and `velum embed-check src/velum` passes unchanged (`release=0.3.2`).


---

## 2026-12-25 — Embedded Velum v0.3.3 Sync (`v0.2.7`)

- Synced all 18 verbatim leaf modules in `src/velum/` from `Velum v0.3.3` (`Velum/src/velum_core/`, full release stamp `3e027c8e87e9caad14e156edaa6f2f470a9f35d603499c5d41481748ba1df4a7`), updating `fence.rs` (JSON-safe `stored_data` neutralization), `git_union.rs` (ancestor NTFS junction & staged `120000` symlink refusal + git env stripping), `root.rs` (exported `is_windows_device_path`), and `toml.rs`/`toml_parse.rs` (`MAX_NESTING_DEPTH = 128`), and pinning `Velum v0.3.3` SHA-256 digests in `tests/velum_copy.rs`.
- Verified `velum embed-check src/velum` (`OK (release=0.3.3 kind=subset files=19 stamp=67a8f0194f8562833757aa1ff2c1ab3791e9967222781ffff5ee3775371d3424)`), `fmt`, `clippy -D warnings`, `cargo test --locked -j 2 -- --test-threads=4` (**73/73 PASS**), release build & `cargo install --path . --locked --force -j 2` SHA-256 parity (`fabrica.exe` `5B5A762D...`, `fabrica-mcp.exe` `49DD866E...`).

---

## 2026-12-25 — Combined Suite #1 Remediation (`C1-RT-4`, `v0.2.8`)

- **`C1-RT-4` [P0] (`src/git_exec.rs`, `src/ecosystems.rs`, `src/probe.rs`, `src/provision.rs`):** Added pure-`std` `#![forbid(unsafe_code)]` `GitExec` (`457` exec LOC) resolving trusted OS `git.exe` strictly from fixed system locations (never `.cmd`/`.bat` from `PATH`), scrubbing all `GIT_*` env vars case-insensitively, pinning `PATH`, setting `GIT_CONFIG_NOSYSTEM=1`, `GIT_CONFIG_GLOBAL=NUL`/`/dev/null`, `-c core.fsmonitor=false`, `-c core.quotepath=false`, `-c safe.directory=*`, Windows `-c core.autocrlf=true` & `CREATE_NO_WINDOW`, and routing all Law G4 `ls-files`, staged `120000` symlink inspection, `provision` clean-worktree `git status`, and hardened `git --version` probes (refusing untrusted `.cmd`/`.bat` wrappers on `PATH`) through `GitExec` while leaving `src/velum/` untouched at `0.3.3`.
- Added `tests/c1_regressions.rs` (`172` exec LOC); verified `<500` exec LOC across all non-velum files (`max=494` in `src/probe.rs`), `0` TODOs, `Cargo.lock`=1 pkg, `velum embed-check src/velum` (`0.3.3` untouched), `fmt --check`, `clippy -D warnings`, `cargo test --locked -j 2 -- --test-threads=4` (**74/74 PASS**), and release build + `cargo install --path . --locked --force -j 2` SHA-256 parity (`fabrica.exe` `F25B4DD0...`, `fabrica-mcp.exe` `9891AAD2...`).

---

## 2026-12-25 — Embedded Velum v0.3.4 Sync (`v0.2.9`)

- Synced all 18 verbatim leaf modules in `src/velum/` from `Velum v0.3.4` (`Velum/src/velum_core/`, full release stamp `9d050961c80b5cee0ff9c37189ae74aa6f7b52d2edee09a1914b59099a01a73c`), updating `compact.rs` (recursive proportional compaction `<= 2048` B), `fence.rs` (automatic prompt-sentinel defanging in `fence_stored_data`), `git_union.rs` (case-insensitive `GIT_*` scrub + `-c core.fsmonitor=false` + `resolve_trusted_git`), and `root.rs` (hardened Windows system-root/drive-relative refusal + UTF-8 char-boundary-safe prefix check), and pinning `Velum v0.3.4` SHA-256 digests in `tests/velum_copy.rs`.
- Verified `velum embed-check src/velum` (`OK (release=0.3.4 kind=subset files=19 stamp=260110a36bb9ed9d57d9866c173beccdbff4b20453316db60f838f8682e37210)`), `fmt --check`, `clippy -D warnings`, `cargo test --locked -j 2 -- --test-threads=4` (**71/71 PASS**), release build & `cargo install --path . --locked --force -j 2` SHA-256 parity (`fabrica.exe` `2F6AC418...`, `fabrica-mcp.exe` `B256D250...`).

---

## 2026-12-25 — Embedded Velum v0.3.5 Sync & `C2-E2E-1` (`v0.2.10`)

- Synced all 20 verbatim leaf modules in `src/velum/` (21 files incl. `mod.rs`) from verified `Velum v0.3.5` (`Velum/src/velum_core/`, full release stamp `07557f3db76bd8a1350d23b5189cfbb3136a6f2e07a838efa382ddf31ba08db1`), adding `git_config.rs` and `os_tools_resolve.rs` and updating `git_union.rs`, `mcp.rs`, `mcp_dispatch.rs`, and `os_tools.rs`, with explicit `LastWriteTime` bumps on every copied `.rs` file and pinned `Velum v0.3.5` SHA-256 digests in `tests/velum_copy.rs`.
- **`C2-E2E-1` (`src/git_exec.rs`, `tests/c1_regressions.rs`):** Replaced hardcoded Windows `-c core.autocrlf=true` with `crate::velum::git_union::windows_system_autocrlf_arg(&clean_git, &clean_root)` so `GIT_CONFIG_NOSYSTEM=1` preserves `<GitInstallDir>/etc/gitconfig` `core.autocrlf` when local `.git/config` omits it without overriding explicit local `core.autocrlf=false`/`input`.
- Verified `velum embed-check src/velum` (`OK (release=0.3.5 kind=subset files=21 stamp=d65392384239e05ab50114f8a9842edb3a569f6c472d005694cc971cf54db8b3)`), `fmt --check`, `clippy -D warnings`, `cargo test --locked -j 2 -- --test-threads=4` (**73/73 PASS**), release build & `cargo install --path . --locked --force -j 2` SHA-256 parity (`fabrica.exe` `E1137D89...`, `fabrica-mcp.exe` `3713F870...`).


---

## 2026-12-25 — Embedded Velum v0.3.6 Sync (`v0.2.11`)

- Synced `src/velum/git_config.rs` (`d89ff66a293a9e75d1485fb6e32b1f891cdcfdd15b2ac82d3b8eff980af3d832`) verbatim from verified `Velum v0.3.6` (`Velum/src/velum_core/`, full 38-file release stamp `b69971e0c5502ac9048d9025aab92a94e30da5690e5231939d9045734ce78e6d`, `MR2-S-15`: UTF-8 BOM stripping, bare boolean keys, `extensions.worktreeConfig` + `.git/config.worktree` lookup, and pre-canonicalization component-wise symlink/reparse checks), explicitly bumped `LastWriteTime`, updated `src/velum/mod.rs` header, and pinned the `Velum v0.3.6` SHA-256 digest in `tests/velum_copy.rs`.
- Verified `velum embed-check src/velum` (`OK (release=0.3.6 kind=subset files=21 stamp=f8701c45ce0428659fbf676291149477a16466c2f4e7cb69fb06640161d6f274)`), `fmt --check`, `clippy -D warnings`, `cargo test --locked -j 2 -- --test-threads=4` (**73/73 PASS**), release build & `cargo install --path . --locked --force -j 2` SHA-256 parity (`fabrica.exe` `6376F722...`, `fabrica-mcp.exe` `0FFC55AF...`).


---

## 2026-12-26 — `ast-grep` / OS `sg` Collision Guard (`v0.2.12`)

- **`src/path_guard.rs` & `src/probe.rs`:** Added `is_system_os_sg_path` (skips Unix system `/usr/bin/sg`, `/bin/sg`, `/usr/sbin/sg`, `/sbin/sg` during `ast-grep` discovery to prevent false `PASS` and false `PATH` shadowing) and `is_unrelated_sg_probe` (rejects unrelated `util-linux` / `shadow-utils` `sg` version output as `NOT_INSTALLED` while preserving real `ast-grep` / `sg <semver>` aliases).
- Added regression test `ast_grep_ignores_unrelated_util_linux_sg_and_accepts_real_sg_alias` in `tests/probe_and_shadow.rs`.
- Verified `<500` executable LOC (`probe.rs` = 498, `path_guard.rs` = 393), `cargo fmt --check`, `cargo clippy --locked --all-targets -- -D warnings`, and `cargo test --locked` all pass cleanly.

---

## 2026-12-27 — Local Cross-OS CI Checker: `fabrica preflight` Phase 1A (`v0.3.0`)

- Implemented read-only local cross-OS CI preflight across 5 single-responsibility pure-`std` modules (all strictly `<500` executable LOC, `#![forbid(unsafe_code)]`, zero external deps, zero silent installs):
  - `src/preflight_exec.rs` (`PreflightExec`, `454` exec LOC): bounded-deadline `cwd` subprocess runner (`env_clear`, `CARGO_INCREMENTAL=0`, `RUSTUP_AUTO_INSTALL=0`), RAII `CleanHomeGuard` (isolating `HOME`/`USERPROFILE`/`APPDATA`/`LOCALAPPDATA`/`XDG_*` while preserving `CARGO_HOME`/`RUSTUP_HOME`), process-tree termination, and trusted `System32\wsl.exe` / UTF-16LE helpers.
  - `src/preflight_opts.rs` (`PreflightOptions`, `400` exec LOC): CLI flag parser and strictly read-only MCP schema + validator (`additionalProperties: false`, static `fmt`/`clippy`/`embed` checks only, `wait_ms` capped at `120s`).
  - `src/preflight_plan.rs` (`PreflightPlan`, `474` exec LOC): single-repo and `--workspace-dir` discovery (`$HOME`/root refusal, `PathGuard` containment, explicit `--repos` typo errors), `rust-toolchain.toml` + `rustup`/system-`rustc` probing (Arch Linux `pacman -S rust` fallback, zero silent downloads), 3-OS target matrix resolution, and auto-detected Velum `EmbedMode`.
  - `src/preflight_report.rs` (`PreflightReport`, `283` exec LOC): 5-state `ToolLedgerState` summary aggregation, `failures[]`-first compact JSON shaping (`<= 4 KiB` CLI / `<= 2 KiB` MCP), table formatting, and clippy/rustfmt/WSL classifiers.
  - `src/preflight.rs` (`PreflightRunner`, `481` exec LOC): bounded sequential/parallel execution for `fmt`, 3-OS cross-target `clippy -D warnings`, auto-detected `embed`, `--clean-home` host `test`, and optional Windows `--wsl`.
- Wired `fabrica preflight` in `src/cli.rs` (`441` exec LOC) and strictly read-only `fabrica_preflight` in `src/mcp.rs` (`302` exec LOC).
- Added `tests/preflight.rs` (10 integration & unit tests) and updated `tests/conventions_and_mcp.rs` (`fabrica-mcp` now exposes 4 strictly read-only tools); authored `wiki-local/funcs-preflight.md` and `wiki-local/versions/v0.3.0.md`; refreshed `COMPLETE_PROJECT_DOCUMENTATION.md`, `README.md`, `AGENTS.md`, `CHANGELOG.md`, and `wiki-local/`.
