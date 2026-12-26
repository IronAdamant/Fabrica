# Fabrica — Function & Module Reference: Catalog, Ecosystems, Prober & Readiness

First-principles reference for the read-only discovery pipeline (`src/catalog.rs`, `src/ecosystems.rs`, `src/probe.rs`, `src/ready.rs`).

---

## 1. `src/catalog.rs` & `src/catalog.toml` (`ToolCatalog`)

- **Why declarative & compiled-in:** Network-fetched install scripts violate offline SecOps policy and create mutable supply-chain drift. Compiling `src/catalog.toml` via `include_str!` guarantees reproducible, zero-network probing and auditing.
- **Key Functions:**
  - `ToolCatalog::load() -> Result<ToolCatalog, String>`: Parses `catalog.toml` using `velum::toml::parse` and validates every tool entry at load time.
  - `ToolCatalog::validate_command_tokens(argv: &[String]) -> Result<(), String>`: Enforces the verified native package manager allowlist (`winget`, `scoop`, `apt-get`, `apt`, `dnf`, `pacman`, `brew`, `cargo`, `uv`, `go`, `npm`, `rustup`, `dotnet`, `composer`), rejects pipe-to-shell substrings (`| sh`, `| bash`, `| iex`, `$(`, `&&`, `||`) and standalone downloader/shell tokens (`curl`, `wget`, `irm`, `iwr`, `iex`, `sh`, `bash`, `pwsh`, `powershell`), and mandates channel hardening (`npm --ignore-scripts`, `cargo install --locked`, `winget --exact --id`).
  - `ToolCatalog::tools_for_ecosystems(active: &[EcosystemKind])`: Selects universal SecOps/docs tools (`ecosystems = ["*"]`) plus tools matching detected repository ecosystems.

---

## 2. `src/ecosystems.rs` (`RepoEcosystems`) & `src/path_guard.rs` (`PathGuard`)

- **Why centralized:** Every subcommand (`ready`, `probe`, `audit`, `baseline`, `provision`) requires identical `$HOME`/filesystem-root refusal, Windows device/NTFS alias safety, and Law G4 working-tree file discovery with fail-closed symlink skip accounting.
- **Key Functions:**
  - `resolve_project_root(project_root, allow_home_root, require_git) -> Result<ResolvedRoot, String>`: Calls `velum::root::validate_root_path` and `velum::root::discover_git_root` so nested subdirectories resolve to the nearest `.git` root while `$HOME`, `USERPROFILE`, `/`, `C:\`, and NTFS Alternate Data Streams fail closed unless explicitly overridden (`allow_home_root: true`). When `require_git == false`, supports pre-`git init` greenfield directories cleanly.
  - `RepoEcosystems::detect(resolved, allow_home_root)`: Uses Law G4 `velum::git_union::collect_git_union_with_home_override`, reconciles staged `120000` git symlinks via `git --no-optional-locks ls-files --stage -z`, fails closed on corrupt `.git/index` (`SubprocessFailed`/`InvalidRoot`), and propagates `skipped_file_count`, `skipped_entries`, and `symlink_escapes` into `ProbeReport`, `ReadyReport`, and `AuditReport`.
  - `PathGuard::ensure_contained_output_path`: Enforces canonical `project_root` containment and refuses `.git`/`.sigillum` internals (including NTFS trailing dot/space aliases), Windows device prefixes/reserved DOS devices, ADS, and symlinks.
  - `is_system_os_sg_path` & `is_unrelated_sg_probe`: Guards `ast-grep`'s optional `sg` alias against Unix system `sg` (set-group) utilities (`/usr/bin/sg`, `/bin/sg`, `/usr/sbin/sg`, `/sbin/sg`, `util-linux`, `shadow-utils`) so unrelated OS `sg` binaries never report false `PASS` or false `PATH` shadowing for `ast-grep`.
  - `RepoEcosystems::from_paths(files)`: Classifies all 10 ecosystems (`Cargo.toml`, `CMakeLists.txt`, `go.mod`, `*.csproj`/`*.sln`, `pyproject.toml`, `composer.json`, `package.json`, `Dockerfile`/`*.dockerfile`, `*.wgsl`/`*.wesl`/`*.hlsl`/`*.glsl`, `*.tf`) plus shader/engine flags (`has_c_cpp`, `has_hlsl_or_glsl`, `has_wgsl_or_wesl`, `has_godot`) consumed by `BaselinePack::clang_format_decision`.

---

## 3. `src/probe.rs` (`ToolchainProber`)

- **Why dual-scope & canonical-dedup:** Developers frequently install CLIs in `~/.local/bin`, `~/.bin`, `~/.cargo/bin`, or Python `Scripts`. Searching only `PATH` misses user-local tools; naive multi-dir search false-flags `~/.cargo/bin` when it is also on `PATH`. Canonicalizing discovered executables deduplicates identical targets while catching genuine shadowing (two distinct binaries of the same name).
- **Key Functions:**
  - `ProbeEnv::from_host(wait_ms)`: Collects live `PATH` dirs and standard user-local bin dirs; tests inject deterministic `ProbeEnv` values without mutating global env vars.
  - `ToolchainProber::probe(resolved, allow_home_root, probe_env) -> Result<ProbeReport, String>`:
    1. Scans all catalog binaries across `PATH` and `user_local_dirs`, skipping nonexistent dirs and broken symlinks without panicking.
    2. Prioritizes universal and active-ecosystem tools first under the overall `wait_ms` deadline (`PER_PROBE_CAP_MS = 1500 ms` per probe via `velum::os_tools::run_with_deadline`).
    3. Emits unambiguous 5-state `ToolLedgerState`: `PASS` (verified version), `FAIL` (non-zero exit or timeout), `NOT_INSTALLED` (absent), `UNSUPPORTED_ENV` (OS mismatch), or `NOT_RUN` (`wait_ms` budget exhausted).

---

## 4. `src/ready.rs` (`ReadyProbe`)

- **Why distinct from `ToolLedgerState`:** Store/service readiness uses `velum::health::HealthState` (`READY` when ecosystems detected, `READY_EMPTY` when zero manifests exist yet universal tools are available, `ERROR` on catalog failure) serialized through `velum::health::ReadyEnvelope` with `schema_version`, `project_root`, and `ecosystems`.
