# Fabrica

[![CI](https://github.com/IronAdamant/Fabrica/actions/workflows/ci.yml/badge.svg)](https://github.com/IronAdamant/Fabrica/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

**Check which developer tools are on your computer, run local Windows/macOS/Linux code checks before pushing, safely add missing starter files without overwriting anything, and export a clean report of what's installed.**

> **Want the deep technical details or using this with an AI coding tool?** Jump straight to [AGENTS.md](AGENTS.md) for exact command flags, security guarantees, schemas, and integration specs.

---

## In Plain English

Starting a new software project—or onboarding onto a new computer—usually means guessing which tools are installed, hunting down old duplicates hiding in your system path, and hoping a setup script doesn't wipe out your existing config files or download random scripts from the internet.

**Fabrica** (*Latin for "workshop"*) keeps your computer's toolkit clean, visible, and under *your* control.

Think of Fabrica as an **organized toolroom inspector**:

- **Looks first, never installs behind your back:** Checks what languages your project uses (Rust, C/C++, Go, .NET, Python, PHP, JavaScript/TypeScript, Docker, shaders, Terraform) and gives an honest list of which offline compilers, linters, and scanners are installed—and which are missing.
- **Catches hidden duplicate tools:** Checks both your system `PATH` and common personal bin folders, warning you if two copies of the same tool exist so an outdated copy can't quietly hijack your work.
- **Catches cross-OS surprises before you push (`fabrica preflight`):** Checks formatting, runs Rust linter checks for Windows, macOS, and Linux targets right on your machine (without VMs or silent downloads), checks embedded Velum core files when present, and runs your test suite inside a clean temporary home folder so hidden assumptions about your personal files show up locally instead of failing CI later.
- **Adds missing starter files without ever overwriting yours:** Can create helpful starter configs (formatting, linting, and code-check rules) for brand-new projects using safe "create only if missing" writes—if you already have a file, Fabrica refuses to touch it.
- **Exports clean compliance reports:** Produces matching Markdown and spreadsheet-ready CSV reports showing installed versions, where each tool comes from, and its open-source license.
- **Human-only installs when you actually want them:** If you choose to install missing tools (`fabrica provision`), it only runs when a real person invokes it in an interactive terminal—never inside an automated AI session—and only through verified system package managers (`winget`, `scoop`, `apt`, `dnf`, `pacman`, `brew`, `cargo`, `uv`, `go`, `npm --ignore-scripts`), never unsafe `curl | sh` scripts.

---

## How to Use It (Plain-English Guide)

Fabrica works **completely on its own** on Windows, macOS, and Linux—no AI tools or outside accounts needed. (If you *do* use [Mem-Harness](https://github.com/IronAdamant/Mem-Harness) with AI coding assistants, Fabrica connects strictly in read-only mode so assistants can inspect tools but never install software.)

### 1. Install It

You only need [Rust](https://www.rust-lang.org/tools/install) (version `1.83` or newer). Fabrica uses zero third-party packages:

```sh
git clone https://github.com/IronAdamant/Fabrica
cd Fabrica
cargo install --path . --locked
```

This installs `fabrica` (for terminal use) and `fabrica-mcp` (a strictly read-only helper for AI coding assistants).

### 2. Check What Is Ready

Run this inside any project folder for a quick health check:

```sh
fabrica ready --json
```

### 3. Everyday Commands

- **See which tools are installed, missing, or shadowed** for the current project:
  ```sh
  fabrica probe --json
  ```
- **Export a matching Markdown report and spreadsheet CSV** of installed tools and open-source licenses:
  ```sh
  fabrica audit --out-md reports/secops.md --out-csv reports/secops.csv --json
  ```
- **Preview which starter config files are missing**, then safely create only the missing ones:
  ```sh
  fabrica baseline --check --json
  fabrica baseline --apply-missing --json
  ```
- **Check a Rust project (or a whole folder of Rust repos) before pushing**—formatting, Windows/macOS/Linux warnings, and clean-environment tests:
  ```sh
  fabrica preflight
  fabrica preflight --workspace-dir "D:\Coding Projects" --checks fmt,clippy,embed
  ```
- **Preview or install missing tools interactively** (human terminal on a clean Git repo only):
  ```sh
  fabrica provision --dry-run
  fabrica provision
  ```

### Built to Stay Safe and Predictable

- **Never overwrites existing files:** Starter configs are created safely in one step only when missing; existing configs stay byte-for-byte untouched.
- **Hard wall against AI-driven installs:** `fabrica provision` refuses to run inside automated or AI-agent sessions, and `fabrica-mcp` does not even include install or file-writing commands.
- **Won't hang on broken tools:** Every version check has a strict time limit (`--wait-ms`, 5 seconds by default) so a broken tool on your computer won't freeze your terminal.
- **Zero outside dependencies:** Written purely with Rust's safe built-in standard library, verified automatically on Linux, macOS, and Windows.

---

## Curious for More?

- **[AGENTS.md](AGENTS.md)** — Full technical reference for AI coding agents and curious engineers (every CLI flag, read-only MCP contract, 26-tool catalog, security guards, exit codes, and suite integration).
- **[COMPLETE_PROJECT_DOCUMENTATION.md](COMPLETE_PROJECT_DOCUMENTATION.md)** — File-by-file inventory of the codebase.
- **[wiki-local/index.md](wiki-local/index.md)** — Architecture overview and detailed internal notes.
- **[wiki-local/spec-project.md](wiki-local/spec-project.md)** — Original engineering specification.
- **[LLM_Development.md](LLM_Development.md)** — Chronological development log.

## License

MIT — see [LICENSE](LICENSE).
