# Fabrica — Function & Module Reference: Baseline, Audit, Provision, CLI & MCP

First-principles reference for the baseline manager, SecOps/SPDX auditor, interactive provisioner, CLI runner, and strictly read-only MCP server (`src/baseline_templates.rs`, `src/baseline.rs`, `src/audit.rs`, `src/provision.rs`, `src/cli.rs`, `src/mcp.rs`).

---

## 1. `src/baseline_templates.rs` (`BaselinePack`) & `src/baseline.rs` (`BaselineManager`)

- **Atomic Non-Clobbering (`temp write + fs::hard_link`):** `BaselineManager::run` writes complete template bytes into a unique sibling temp file (`.<name>.fabrica-tmp-<pid>-<hex>`) via `create_new(true)` and publishes it atomically via `fs::hard_link(&tmp, &target)` (always removing the temp file on exit). Even under multi-process creation races, `AlreadyExists` losers never observe a 0-byte torn file and report `preserved_brownfield` with the full SHA-256 digest intact.
- **`.clang-format` Fence (`BaselinePack::clang_format_decision`):**
  - Permitted strictly for C/C++/HLSL/GLSL repositories.
  - Hard-excluded (`status: "fenced_excluded"`) whenever Godot markers (`project.godot`, `*.gd`, `*.gdshader`) are present or when a shader repo contains only WGSL/WESL (`*.wgsl`, `*.wesl`).
- **Starter Assets:** `.clang-format`, `.clang-tidy`, `Directory.Build.props`, `tools/ast-grep/sgconfig.yml`, `tools/ast-grep/rules/no-suppression-smuggling.yml`, `tools/ast-grep/rules/no-pipe-to-shell.yml`, `cmake/SanitizerAllocatorGuard.cmake` (`!ENABLE_SANITIZERS`), and `tools/fabrica/allocator_guard.rs.template` (`not(miri)` / `not(feature = "sanitizers")`).
- **Symlink & Escape Refusal:** `validate_rel_target` and `ensure_safe_parents` inspect every path component via `fs::symlink_metadata`, refusing symlinks, `..` traversal, non-directory parent collisions, and canonical escapes outside `project_root`.

---

## 2. `src/audit.rs` (`SecOpsAuditor`)

- **1-to-1 Markdown & OWASP-Safe RFC 4180 CSV Parity:** `SecOpsAuditor::build` creates one ordered `Vec<AuditRow>` over the exact 9 columns (`tool,stage,version,channel,spdx_license,license_category,offline_flags,path_shadowing,status`) and renders both Markdown (`md_escape` escaping `\ | \` [ ] < >`, plus CommonMark-safe multi-backtick `md_inline_code` for `project_root`) and CRLF-terminated RFC 4180 CSV (`rfc4180_escape` prepending `'` before OWASP formula triggers `=,+,-,@,\t,\r`, including inside quotes).
- **Compliance Sections:** Markdown output documents mandatory offline/no-telemetry flags (`trivy --offline-scan --skip-db-update --disable-telemetry`, `opengrep --metrics=off`, `lychee --offline`, `golangci-lint --modules-download-mode=readonly`, `gitleaks --no-git --redact`) and the **Out-of-Process CLI Copyleft Non-Propagation Posture** for `GPL-3.0-only`, `GPL-2.0-only`, `LGPL-2.1-only`, and `MPL-2.0` tools.
- **Safe Output Writer:** `SecOpsAuditor::write_report_file` rejects NUL bytes, Windows device prefixes (`\\?\`, `\\.\`, `//?/`, `//./`, `\??\`), Windows reserved DOS device names (`CON`, `PRN`, `AUX`, `NUL`, `COM1..9`, `LPT1..9`, `CONIN$`, `CONOUT$`, `CLOCK$`, with or without extensions/trailing dots/spaces), NTFS ADS, `..` traversal, `.git` and `.sigillum` internals (normalized case-insensitively for NTFS trailing dots/spaces both pre- and post-canonicalization), `$HOME`/filesystem roots, outside-root paths, and symlink targets/ancestors.

---

## 3. `src/provision.rs` (`InteractiveProvisioner`)

- **CLI-Only Defense in Depth:** Never registered in `fabrica-mcp`.
- **Fail-Closed Gates (in strict order):**
  1. `detect_agent_session`: Hard-refuses `CLAUDECODE`, `CLAUDE_CODE_*`, `ANTIGRAVITY_*`, `LEGATUS_SUBAGENT`, `LEGATUS_RUN_ID`, `LEGATUS_TIER`, `LEGATUS_ROLE`, `MEM_HARNESS_SUBAGENT`, `HARNESS_SUBAGENT`, `SWARM_WORKER`, and non-`"0"`/`"false"` `MEM_HARNESS` (case-insensitive).
  2. Interactive TTY gate: Requires BOTH `stdin.is_terminal()` AND `stdout.is_terminal()`.
  3. `resolve_project_root(..., require_git = true)` + `verify_clean_tracked_worktree`: Runs `git --no-optional-locks status --short --untracked-files=no` (with `GIT_OPTIONAL_LOCKS=0`, `GIT_TERMINAL_PROMPT=0`, `Stdio::null()`) BEFORE and AFTER provisioning; fails closed if tracked files are dirty.
  4. Re-validates every channel argv via `ToolCatalog::validate_command_tokens` and invokes native binaries directly (`Command::new(&argv[0])`, zero shell) with `npm_config_ignore_scripts=true` and `HOMEBREW_NO_AUTO_UPDATE=1`.

---

## 4. `src/cli.rs` (`CliRunner`) & `src/mcp.rs` (`FabricaMcpHandler`)

- **`CliRunner`:** Dispatches `ready`, `probe`, `audit`, `baseline` (`--check` / `--apply-missing`), `provision` (`--category`, `--dry-run`), and `preflight` (local cross-OS CI checker; see [funcs-preflight.md](funcs-preflight.md)); enforces compact response shaping via `velum::compact` (`<= 2 KiB` default for `ready`/`probe`/`audit`/`baseline`, `<= 4 KiB` default for `preflight` with `failures[]` first; `--verbose` for full payload) and strict exit codes (`0` ok, `1` refused/failed gate, `2` usage/IO).
- **`FabricaMcpHandler`:** Served by `src/bin/fabrica-mcp.rs` via `velum::mcp::serve_stdio(&handler, Access::ReadOnly)` (rejecting unknown CLI args with exit `2`). Registers strictly 4 read-only tools (`fabrica_ready`, `fabrica_probe`, `fabrica_audit`, `fabrica_preflight`), enforces `additionalProperties: false` per tool (`ErrorClass::InvalidParams`), restricts `fabrica_preflight` to static checks (`fmt`, `clippy`, `embed`), physically omits `provision` and `baseline`, refuses `$HOME`/roots with `ErrorClass::PolicyDenied`, and returns compact `<= 2 KiB` payloads by default.
