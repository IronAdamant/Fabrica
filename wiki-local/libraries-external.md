# Fabrica — External Dependencies & Out-of-Process Adapters

---

## 1. Zero External Rust Crate Dependencies (Hard Invariant)

Fabrica compiles strictly against the Rust standard library (`std`, `core`, `alloc`) on Rust `1.83.0` (`edition = "2021"`):

- `[dependencies]` — **EMPTY**
- `[dev-dependencies]` — **EMPTY**
- `[build-dependencies]` — **EMPTY**
- `Cargo.lock` — strictly **`1` package** (`fabrica`)
- `#![forbid(unsafe_code)]` enforced at crate root

**Mechanical Enforcement:** `tests/zero_deps.rs` verifies empty dependency tables and `Cargo.lock` package count == `1` on every `cargo test --locked` run.

---

## 2. Verified Out-of-Process Package Channels (Interactive `provision` CLI Only)

Fabrica **never** invokes package managers during `probe`, `audit`, `baseline`, or any `fabrica-mcp` call, and **hard-forbids pipe-to-shell scripts** (`curl | sh`, `wget | sh`, `irm | iex`). Only explicit interactive human `fabrica provision` sessions may invoke these verified native channels:

| Channel CLI | Target OS / Ecosystem | Hardened Invocation Policy |
| :--- | :--- | :--- |
| `winget` | Windows | Strictly `winget install --exact --id <verified-id> --silent --accept-package-agreements` (never ambiguous name search). |
| `scoop` | Windows (user-local) | Official manifest buckets only; shim-isolated so host `clang` is never shadowed. |
| `apt` / `dnf` / `pacman` | Linux | Official OS repositories only; explicit package names from embedded catalog. |
| `brew` | macOS | Official Homebrew formulae only (`HOMEBREW_NO_AUTO_UPDATE=1` when offline/pinned). |
| `cargo` | Rust tools | Strictly `cargo install --locked <crate>` (refuses unlocked dependency resolution). |
| `uv` | Python tools | `uv tool install <tool>` in isolated tool environments. |
| `go` | Go tools | `go install <module>@<version>` verified via `sum.golang.org` (`GOSUMDB`). |
| `npm` | Node / JS tools | Mandatory `--ignore-scripts` (`npm_config_ignore_scripts=true`) preventing install-hook code execution. |

---

## 3. Read-Only Probed Offline Developer CLIs (`probe` & `audit`)

`fabrica probe` and `fabrica audit` inspect host binaries read-only (`--version` under bounded deadline via `velum::os_tools::run_with_deadline`) across `PATH` and user-local bin dirs (`~/.local/bin`, `~/.bin`, `~/.cargo/bin`, Python `Scripts`). Representative offline tool families in the embedded catalog:

| Tool Family | Examples | Mandatory Offline / No-Telemetry Flags Verified |
| :--- | :--- | :--- |
| Git & VCS | `git` | `--no-optional-locks`, `GIT_OPTIONAL_LOCKS=0`, `GIT_TERMINAL_PROMPT=0` |
| AST & Anti-Smuggling | `ast-grep` (`sg`), `opengrep` | `opengrep --metrics=off`; `ast-grep` local `tools/ast-grep/sgconfig.yml` |
| SecOps & Secret Scanners | `trivy`, `gitleaks` | `trivy --offline-scan --skip-db-update --disable-telemetry`; `gitleaks --redact` |
| Docs & Link Hygiene | `rumdl`, `lychee`, `typos` | `lychee --offline` (local link verification without outbound network calls) |
| Language Toolchains | `rustc`, `cargo`, `clang`, `clang-format`, `clang-tidy`, `cmake`, `go`, `golangci-lint`, `dotnet`, `python`, `ruff`, `php`, `node`, `hadolint`, `tflint` | `golangci-lint --modules-download-mode=readonly`; `cargo --offline --locked` |

Every absent binary reports `NOT_INSTALLED` (or `UNSUPPORTED_ENV` on OS mismatch) — never false-green `PASS`.
