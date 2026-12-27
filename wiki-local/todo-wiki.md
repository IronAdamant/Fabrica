# Fabrica — Implementation & Wiki Checklist

> **Zero-TODO Policy:** Unresolved `// TODO` markers are forbidden in committed source code. Every code change MUST update `COMPLETE_PROJECT_DOCUMENTATION.md`, `LLM_Development.md`, relevant `wiki-local/` pages (`funcs-*.md`), and `wiki-local/versions/`.

---

## Phase 0.0 — Specification & Wiki Bootstrap
- [x] Lock project name **`Fabrica`** and Backend `#18` (`toolchain-provisioner-audit`).
- [x] Author root 3-file doc set (`README.md`, `COMPLETE_PROJECT_DOCUMENTATION.md`, `LLM_Development.md`).
- [x] Author `wiki-local/spec-project.md`, `index.md`, `glossary.md`, `libraries-internal.md`, `libraries-external.md`, `todo-wiki.md`, and `versions/v0.1.0.md`.
- [x] Pass Phase 0.0 specification audit.

## Phase 1 — Pure-`std` Core, Velum v0.3.0 Embed, Catalog & Prober
- [x] Create `Cargo.toml` (`fabrica`, zero external deps, `edition = "2021"`), `rust-toolchain.toml` (`1.83.0`), `.gitignore`, `LICENSE`, `Cargo.lock` (1 package).
- [x] Embed `Velum v0.3.0` 19-file subset into `src/velum/`; add `tests/zero_deps.rs` and `tests/velum_copy.rs`; verify `velum embed-check src/velum`.
- [x] Implement `src/catalog.toml` + `src/catalog.rs` (`ToolCatalog`, 319 exec LOC) with zero-pipe-to-shell invariant.
- [x] Implement `src/ecosystems.rs` (`RepoEcosystems`, 174 exec LOC) and `src/probe.rs` (`ToolchainProber`, 436 exec LOC) covering 10 ecosystems, `PATH` + user-local bin dirs, `PATH` shadowing detection, broken-symlink safety, bounded `wait_ms`, and 5-state `tool_ledger`.
- [x] Add `wiki-local/funcs-probe.md` and `tests/probe_and_shadow.rs`.

## Phase 2 — Atomic Non-Clobbering Greenfield/Brownfield Baseline Manager
- [x] Implement `src/baseline_templates.rs` (`BaselinePack`, 171 exec LOC) containing `.clang-format`, `.clang-tidy`, `Directory.Build.props`, starter `tools/ast-grep/` rule packs, and `!ENABLE_SANITIZERS`/Miri allocator guard templates.
- [x] Implement `src/baseline.rs` (`BaselineManager`, 316 exec LOC) using `OpenOptions::new().write(true).create_new(true)` (`O_CREAT|O_EXCL`), `.clang-format` C/C++/HLSL/GLSL fence, race-safe directory creation, and symlink/escape refusal.
- [x] Add `tests/baseline_non_clobber.rs` verifying SHA-256 unchanged on brownfield configs, concurrent race safety, WGSL/WESL/Godot fencing, and parent collision/symlink refusal.

## Phase 3 — SecOps/SPDX Auditor, TTY-Only Provisioner, CLI/MCP & Install
- [x] Implement `src/audit.rs` (`SecOpsAuditor`, 346 exec LOC) emitting 1-to-1 row-parity Markdown + RFC 4180 CSV with copyleft CLI posture, offline flag verification, and safe file writer.
- [x] Implement `src/provision.rs` (`InteractiveProvisioner`, 412 exec LOC) enforcing TTY check, agent-env refusal, pre/post clean tracked worktree check, verified native channels (`npm_config_ignore_scripts=true`), and shim isolation.
- [x] Implement `src/ready.rs` (90 exec LOC), `src/cli.rs` (365 exec LOC), `src/mcp.rs` (249 exec LOC, strictly read-only `fabrica_ready`, `fabrica_probe`, `fabrica_audit`), `src/main.rs`, `src/bin/fabrica-mcp.rs`.
- [x] Add `tests/audit_and_provision.rs` and `tests/conventions_and_mcp.rs`.
- [x] Update `COMPLETE_PROJECT_DOCUMENTATION.md`, `LLM_Development.md`, `wiki-local/funcs-*.md`, and `wiki-local/versions/v0.2.0.md`.
- [x] Pass `cargo fmt --check`, `cargo clippy --locked --all-targets -j 2 -- -D warnings`, `cargo test --locked -j 2`, `velum embed-check src/velum`, `cargo build --release --locked -j 2`, and `cargo install --path . --locked --force -j 2`.

## Phase 4 — Local Cross-OS CI Checker (`fabrica preflight`)
- [x] **Phase 1A (Windows):** Implement `src/preflight_exec.rs`, `src/preflight_opts.rs`, `src/preflight_plan.rs`, `src/preflight_report.rs`, and `src/preflight.rs` (all `<500` exec LOC, `#![forbid(unsafe_code)]`, zero external deps).
- [x] Wire `fabrica preflight` CLI and strictly read-only MCP `fabrica_preflight` (`fmt`/`clippy`/`embed` only, `additionalProperties: false`).
- [x] Add `tests/preflight.rs`, `wiki-local/funcs-preflight.md`, and `wiki-local/versions/v0.3.0.md`; verify 3-OS cross-target clippy, tests, and dogfooding on Windows.
- [ ] **Phase 1B (macOS):** Verify natively on macOS (`aarch64-apple-darwin` host + cross-target Windows/Linux clippy + clean-home native tests).
- [ ] **Phase 1C (Arch Linux):** Verify natively on Arch Linux (both `rustup` and `pacman -S rust` paths + `XDG_*` clean-home isolation + cross-target Windows/macOS clippy).
