# Fabrica — Glossary

First-principles definitions for **Fabrica** (Idea 2.4, Backend `#18`).

---

- **Atomic Non-Clobbering (`O_CREAT | O_EXCL` / `create_new(true)`):** OS kernel guarantee that creating a baseline file succeeds ONLY if the path does not already exist — preventing TOCTOU overwrite races against existing brownfield configuration files.
- **Brownfield Repository:** An existing codebase with established formatters (`.clang-format`, `Directory.Build.props`), ABI flags, or custom allocators. Fabrica strictly preserves brownfield configs untouched and recommends diff-scoped zero-new-warnings ratchets.
- **Copyleft Out-of-Process Non-Propagation Posture:** Compliance documentation clarifying that running `GPL-3.0`, `LGPL-2.1`, or `MPL-2.0` developer CLIs strictly out-of-process (via pipes/exit codes during local dev/CI) does not link copyleft code into compiled application deliverables.
- **Greenfield Repository:** A new or unconfigured repository lacking baseline formatter, static-analysis, or `ast-grep` anti-smuggling rule configs, where `fabrica baseline --apply-missing` lays down vetted starter configs atomically.
- **`HealthState` (5-State):** Store/service readiness enum from `Velum v0.3.0` (`UNINDEXED | INDEXING | READY_EMPTY | READY | ERROR`), strictly distinct from verification `ToolLedgerState`.
- **Interactive TTY Gate:** Security invariant requiring BOTH `stdin` and `stdout` to be live human terminals AND zero agent-session environment variables (`CLAUDECODE`, `CLAUDE_CODE_*`, `ANTIGRAVITY_*`, `MEM_HARNESS=1`) before `fabrica provision` is permitted to run.
- **Offline / No-Telemetry Flags:** Mandatory CLI arguments ensuring scanners never phone home or download unsigned databases during local verification (e.g., `trivy --offline-scan --skip-db-update --disable-telemetry`, `opengrep --metrics=off`, `lychee --offline`, `golangci-lint --modules-download-mode=readonly`).
- **`PATH` Shadowing:** Condition in which two or more distinct executable files sharing the same command name exist across `PATH` and user-local bin directories (`~/.local/bin`, `~/.bin`, `~/.cargo/bin`, Python `Scripts`), risking unintended shim override or binary hijacking.
- **Pipe-to-Shell Ban:** Hard SecOps prohibition against `curl | sh`, `wget | sh`, `irm | iex`, or any remote shell-piping install recipe anywhere in Fabrica's catalog or provisioner.
- **RFC 4180 CSV Sidecar:** Machine-parseable comma-separated compliance table emitted alongside the Markdown audit report with exact 1-to-1 row parity and standard RFC 4180 field quoting.
- **Sanitizer-Gated Allocator Guard (`!ENABLE_SANITIZERS`):** Starter build/code guard ensuring custom allocators (e.g., jemalloc/mimalloc) automatically disable under ASan, TSan, UBSan, or Miri so memory/race sanitizers remain operational.
- **SPDX License Identifier:** Standardized machine-readable license tag (e.g., `MIT`, `Apache-2.0`, `GPL-3.0`) recorded for every tool in Fabrica's declarative catalog and compliance audit.
- **`ToolLedgerState` (5-State):** Probed/executed tool status enum from `Velum` (`PASS | FAIL | NOT_INSTALLED | UNSUPPORTED_ENV | NOT_RUN`).
