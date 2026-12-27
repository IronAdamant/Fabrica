# Fabrica — Wiki Index

Local engineering documentation for **Fabrica** (Declarative Offline Toolchain Provisioner, Baseline & SecOps Auditor — Backend `#18`).

---

## Architecture Overview

```mermaid
flowchart TD
    user["Human Operator CLI / Read-Only MCP Client"] --> cli["fabrica CLI (src/cli.rs)"]
    user --> mcp["fabrica-mcp Read-Only Server (src/mcp.rs)"]
    cli --> eco["Root & Ecosystem Classifier (src/ecosystems.rs)"]
    mcp --> eco
    eco --> velum_root["Velum Root & Law G4 Union (src/velum/root.rs, git_union.rs)"]
    cli --> ready["Ready Probe (src/ready.rs)"]
    mcp --> ready
    catalog["Embedded Declarative Catalog (src/catalog.toml, src/catalog.rs)"] --> probe["Ecosystem & PATH/Shadow Prober (src/probe.rs)"]
    eco --> probe
    probe --> audit["SecOps & SPDX MD/CSV Auditor (src/audit.rs)"]
    eco --> base["Non-Clobbering Baseline Manager: atomic create_new (src/baseline.rs)"]
    tmpl["Greenfield Starter Templates (src/baseline_templates.rs)"] --> base
    eco --> prov["TTY-Only Interactive Provisioner (src/provision.rs)"]
    catalog --> prov
    cli --> prov
    cli --> base
    cli --> pf["Local Cross-OS CI Preflight (src/preflight*.rs)"]
    mcp -->|"Read-only fmt/clippy/embed"| pf
    audit --> compact["Compact Response Shaper (src/velum/compact.rs)"]
    probe --> compact
    pf --> compact
    base -->|"Starter tools/ast-grep/ packs"| chisel["Chisel RunnerGate"]
    probe -->|"Uniform 5-state tool_ledger"| harness["Mem-Harness Suite (Backend 18)"]
```

---

## Wiki Pages

| Page | Purpose |
| :--- | :--- |
| [spec-project.md](spec-project.md) | Complete Phase 0.0 engineering specification: embedded catalog, prober, shadow detector, atomic `O_CREAT\|O_EXCL` baseline manager, SecOps/SPDX MD+CSV auditor, TTY-only provisioner, and acceptance criteria. |
| [glossary.md](glossary.md) | First-principles definitions of provisioning, greenfield/brownfield fencing, `PATH` shadowing, SPDX, and suite terms. |
| [libraries-internal.md](libraries-internal.md) | `<500` LOC internal modules (`src/`) and embedded `Velum v0.3.6` core subset (`src/velum/`). |
| [libraries-external.md](libraries-external.md) | Zero external Rust crate policy + verified native package managers & probed offline developer CLIs. |
| [funcs-probe.md](funcs-probe.md) | First-principles API & behavior guide for `catalog`, `ecosystems`, `probe`, and `ready`. |
| [funcs-baseline-audit-provision.md](funcs-baseline-audit-provision.md) | First-principles API & behavior guide for `baseline_templates`, `baseline`, `audit`, `provision`, `cli`, and `mcp`. |
| [funcs-preflight.md](funcs-preflight.md) | First-principles API & behavior guide for `preflight_exec`, `preflight_opts`, `preflight_plan`, `preflight_report`, and `preflight`. |
| [todo-wiki.md](todo-wiki.md) | Phased implementation and verification checklist. |
| [versions/v0.1.0.md](versions/v0.1.0.md) | Initial Phase 0.0 specification log (`2026-12-25`). |
| [versions/v0.2.0.md](versions/v0.2.0.md) | Phases 1–3 implementation release log (`2026-12-25`). |
| [versions/v0.2.1.md](versions/v0.2.1.md) | Pass #1 Adversarial QA remediation log (`F1–F2`, `2026-12-25`). |
| [versions/v0.2.3.md](versions/v0.2.3.md) | Embedded `Velum v0.3.1` core subset sync log (`2026-12-25`). |
| [versions/v0.2.4.md](versions/v0.2.4.md) | Meta-Adversarial Review #1 remediation log (`MR1-22`, `2026-12-25`). |
| [versions/v0.2.5.md](versions/v0.2.5.md) | Embedded `Velum v0.3.2` core subset sync log (`2026-12-25`). |
| [versions/v0.2.6.md](versions/v0.2.6.md) | Pass #2 Adversarial QA remediation log (`F-P2-1`..`F-P2-6`, `2026-12-25`). |
| [versions/v0.2.7.md](versions/v0.2.7.md) | Embedded `Velum v0.3.3` core subset sync log (`2026-12-25`). |
| [versions/v0.2.8.md](versions/v0.2.8.md) | Combined Suite #1 remediation log (`C1-RT-4`, `2026-12-25`). |
| [versions/v0.2.9.md](versions/v0.2.9.md) | Embedded `Velum v0.3.4` core subset sync log (`2026-12-25`). |
| [versions/v0.2.10.md](versions/v0.2.10.md) | Embedded `Velum v0.3.5` core subset sync + `C2-E2E-1` log (`2026-12-25`). |
| [versions/v0.2.11.md](versions/v0.2.11.md) | Embedded `Velum v0.3.6` core subset sync log (`2026-12-25`). |
| [versions/v0.2.12.md](versions/v0.2.12.md) | `ast-grep` / OS `sg` collision guard log (`2026-12-26`). |
| [versions/v0.3.0.md](versions/v0.3.0.md) | `fabrica preflight` local cross-OS CI checker (Phase 1A) log (`2026-12-27`). |

---

## Top-Level Repository Documents

| Document | Purpose |
| :--- | :--- |
| [README.md](../README.md) | Plain-English overview, CLI/MCP quickstart, zero-dep guarantee, standalone vs. Mem-Harness integration. |
| [COMPLETE_PROJECT_DOCUMENTATION.md](../COMPLETE_PROJECT_DOCUMENTATION.md) | Full file table (`path \| purpose \| deps \| wiki link`) and modularity ledger. |
| [LLM_Development.md](../LLM_Development.md) | Append-only chronological development log and phase table. |
