//! Repository discovery, toolchain probing, and 3-OS target matrix planner (`PreflightPlan`).
//!
//! First principles: resolves either a single repository or child Rust git
//! repositories inside `--workspace-dir` (enforcing `velum::root` `$HOME`/root
//! refusal and `PathGuard` containment), reads `rust-toolchain.toml`, probes
//! `rustup` vs. system `rustc` (supporting both `rustup` and Arch Linux
//! `pacman -S rust` without ever triggering silent downloads), and resolves the
//! 3-OS target matrix and auto-detected Velum embed mode.

use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::ecosystems::resolve_project_root;
use crate::path_guard::is_within_root;
use crate::preflight_exec::{ExecSpec, PreflightExec};
use crate::preflight_opts::{PreflightCheck, PreflightOptions};
use crate::velum::os_tools::{resolve_command, resolve_trusted_sibling};
use crate::velum::root::{
    has_git_marker, normalize_separators, strip_verbatim_prefix, validate_root_path,
};
use crate::velum::toml::{parse as parse_toml, TomlValue};

const METADATA_PROBE_TIMEOUT: Duration = Duration::from_secs(5);

/// Auto-detected Velum conformance/embed verification mode for a repository.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EmbedMode {
    None,
    ConformanceLedger,
    VelumDirs(Vec<PathBuf>),
}

/// Per-repository execution plan produced by [`PreflightPlan::build`].
#[derive(Debug, Clone)]
pub struct RepoPlan {
    pub name: String,
    pub root: PathBuf,
    pub has_cargo_toml: bool,
    pub is_workspace: bool,
    pub has_cargo_lock: bool,
    pub toolchain_channel: Option<String>,
    pub toolchain_installed: bool,
    pub host_target: String,
    pub installed_targets: Vec<String>,
    pub resolved_targets: Vec<String>,
    pub embed_mode: EmbedMode,
}

/// Complete resolved preflight plan across one or more repositories.
#[derive(Debug, Clone)]
pub struct PreflightPlan {
    pub host_os: String,
    pub host_target: String,
    pub has_rustup: bool,
    pub clean_home: bool,
    pub strict_targets: bool,
    pub no_fail_fast: bool,
    pub checks: Vec<PreflightCheck>,
    pub jobs: usize,
    pub wait_ms: u64,
    pub wsl_distro: Option<String>,
    pub cargo_bin: Option<PathBuf>,
    pub rustup_bin: Option<PathBuf>,
    pub velum_bin: Option<PathBuf>,
    pub repos: Vec<RepoPlan>,
    pub skipped_repos: Vec<String>,
}

#[derive(Debug, Clone)]
struct ToolchainSnapshot {
    toolchain_installed: bool,
    host_target: String,
    installed_targets: Vec<String>,
}

impl PreflightPlan {
    /// Builds the full repository & target plan without mutating files or downloading toolchains.
    pub fn build(opts: &PreflightOptions) -> Result<Self, String> {
        let (repo_roots, skipped_repos) = discover_target_repos(opts)?;
        let cargo_bin = resolve_toolchain_bin("cargo");
        let rustc_bin = resolve_toolchain_bin("rustc");
        let rustup_bin = resolve_toolchain_bin("rustup");
        let velum_bin = resolve_trusted_velum();

        let installed_toolchains = rustup_bin
            .as_deref()
            .map(|r| list_rustup_toolchains(r, &repo_roots[0]))
            .unwrap_or_default();
        let default_host = rustc_bin
            .as_deref()
            .and_then(|r| probe_rustc_host(r, &env::temp_dir(), true))
            .unwrap_or_else(compile_time_host_target);

        let mut cache: BTreeMap<Option<String>, ToolchainSnapshot> = BTreeMap::new();
        let mut repos = Vec::with_capacity(repo_roots.len());
        for root in repo_roots {
            let name = root
                .file_name()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_else(|| normalize_separators(&root));
            let cargo_toml = root.join("Cargo.toml");
            let has_cargo_toml = is_regular_file(&cargo_toml);
            let is_workspace = has_cargo_toml && cargo_toml_is_workspace(&cargo_toml);
            let has_cargo_lock = is_regular_file(&root.join("Cargo.lock"));
            let toolchain_channel = read_toolchain_channel(&root);

            let snap = cache
                .entry(toolchain_channel.clone())
                .or_insert_with(|| {
                    probe_toolchain_snapshot(
                        &root,
                        toolchain_channel.as_deref(),
                        rustup_bin.as_deref(),
                        rustc_bin.as_deref(),
                        &installed_toolchains,
                        &default_host,
                    )
                })
                .clone();

            let resolved_targets =
                resolve_target_matrix(&opts.targets, &snap.host_target, &snap.installed_targets);
            repos.push(RepoPlan {
                name,
                embed_mode: detect_embed_mode(&root),
                root,
                has_cargo_toml,
                is_workspace,
                has_cargo_lock,
                toolchain_channel,
                toolchain_installed: snap.toolchain_installed,
                host_target: snap.host_target,
                installed_targets: snap.installed_targets,
                resolved_targets,
            });
        }

        let host_target = repos
            .first()
            .map(|r| r.host_target.clone())
            .unwrap_or(default_host);
        Ok(Self {
            host_os: host_os_label().to_string(),
            host_target,
            has_rustup: rustup_bin.is_some(),
            clean_home: opts.clean_home,
            strict_targets: opts.strict_targets,
            no_fail_fast: opts.no_fail_fast,
            checks: opts.checks.clone(),
            jobs: opts.jobs,
            wait_ms: opts.wait_ms,
            wsl_distro: opts.wsl_distro.clone(),
            cargo_bin,
            rustup_bin,
            velum_bin,
            repos,
            skipped_repos,
        })
    }
}

/// Resolves OS aliases (`windows`, `macos`, `linux`) and explicit triples into
/// a deduplicated list of concrete rustc target triples.
pub fn resolve_target_matrix(
    requested: &[String],
    host_target: &str,
    installed_targets: &[String],
) -> Vec<String> {
    let has = |t: &str| installed_targets.iter().any(|x| x == t);
    let pick = |pref: &str, alt: &str| {
        if has(pref) {
            pref
        } else if has(alt) {
            alt
        } else {
            pref
        }
        .to_string()
    };
    let mut out = Vec::new();
    for tok in requested {
        let resolved = match tok.trim().to_ascii_lowercase().as_str() {
            "windows" if host_target.contains("-pc-windows-") => host_target.to_string(),
            "windows" => pick("x86_64-pc-windows-msvc", "x86_64-pc-windows-gnu"),
            "macos" if host_target.ends_with("-apple-darwin") => host_target.to_string(),
            "macos" => pick("aarch64-apple-darwin", "x86_64-apple-darwin"),
            "linux" if host_target.contains("-linux-") => host_target.to_string(),
            "linux" => pick("x86_64-unknown-linux-gnu", "x86_64-unknown-linux-musl"),
            _ => tok.trim().to_string(),
        };
        if !out.contains(&resolved) {
            out.push(resolved);
        }
    }
    out
}

/// Checks whether a pinned `rust-toolchain.toml` channel matches any installed rustup entry.
pub fn toolchain_channel_is_installed(channel: &str, installed: &[String]) -> bool {
    let ch = channel.trim();
    ch.is_empty()
        || installed.iter().any(|line| {
            let name = line.split_whitespace().next().unwrap_or("");
            name == ch || name.starts_with(&format!("{ch}-"))
        })
}

fn discover_target_repos(opts: &PreflightOptions) -> Result<(Vec<PathBuf>, Vec<String>), String> {
    let Some(ref ws) = opts.workspace_dir else {
        let resolved =
            resolve_project_root(opts.project_root.as_deref(), opts.allow_home_root, false)?;
        return Ok((vec![resolved.root], Vec::new()));
    };
    let validated = validate_root_path(ws, opts.allow_home_root).map_err(|e| e.to_string())?;
    let canon_ws = fs::canonicalize(&validated)
        .map(|p| strip_verbatim_prefix(&p))
        .map_err(|e| format!("workspace_dir '{}' inaccessible: {e}", validated.display()))?;
    validate_root_path(&canon_ws, opts.allow_home_root).map_err(|e| e.to_string())?;
    if !canon_ws.is_dir() {
        return Err(format!(
            "workspace_dir is not a directory: '{}'",
            canon_ws.display()
        ));
    }
    let mut entries: Vec<_> = fs::read_dir(&canon_ws)
        .map_err(|e| format!("failed to read workspace_dir: {e}"))?
        .flatten()
        .collect();
    entries.sort_by_key(|e| e.file_name().to_string_lossy().to_ascii_lowercase());

    let (mut found, mut skipped) = (Vec::new(), Vec::new());
    for ent in entries {
        let name = ent.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        let path = ent.path();
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.file_type().is_symlink() || is_reparse_point(&meta) || !meta.is_dir() {
            skipped.push(name);
            continue;
        }
        let Ok(child) = fs::canonicalize(&path).map(|p| strip_verbatim_prefix(&p)) else {
            skipped.push(name);
            continue;
        };
        if !is_within_root(&child, &canon_ws) {
            skipped.push(name);
            continue;
        }
        if !opts.repos.is_empty() && !matches_repo_filter(&name, &opts.repos) {
            continue;
        }
        if has_git_marker(&child) && is_regular_file(&child.join("Cargo.toml")) {
            found.push(child);
        } else {
            skipped.push(name);
        }
    }
    for req in &opts.repos {
        let matched = found.iter().any(|p| {
            p.file_name()
                .map(|n| matches_repo_filter(&n.to_string_lossy(), std::slice::from_ref(req)))
                .unwrap_or(false)
        });
        if !matched {
            return Err(format!(
                "requested repo '{req}' not found as a Rust git repo inside '{}'",
                normalize_separators(&canon_ws)
            ));
        }
    }
    if found.is_empty() {
        return Err(format!(
            "no Rust git repositories found inside workspace_dir '{}'",
            normalize_separators(&canon_ws)
        ));
    }
    Ok((found, skipped))
}

fn matches_repo_filter(name: &str, filter: &[String]) -> bool {
    filter.iter().any(|f| {
        if cfg!(windows) {
            f.eq_ignore_ascii_case(name)
        } else {
            f == name
        }
    })
}

fn probe_toolchain_snapshot(
    repo_root: &Path,
    channel: Option<&str>,
    rustup_bin: Option<&Path>,
    rustc_bin: Option<&Path>,
    installed_toolchains: &[String],
    default_host: &str,
) -> ToolchainSnapshot {
    if let (Some(ch), Some(_)) = (channel, rustup_bin) {
        if !installed_toolchains.is_empty()
            && !toolchain_channel_is_installed(ch, installed_toolchains)
        {
            return ToolchainSnapshot {
                toolchain_installed: false,
                host_target: default_host.to_string(),
                installed_targets: Vec::new(),
            };
        }
    }
    let preserve_tc = channel.is_none();
    let host_target = rustc_bin
        .and_then(|r| probe_rustc_host(r, repo_root, preserve_tc))
        .unwrap_or_else(|| default_host.to_string());
    let installed_targets = if let Some(rustup) = rustup_bin {
        let mut t = list_rustup_targets(rustup, repo_root, preserve_tc);
        if t.is_empty() {
            t.push(host_target.clone());
        }
        t
    } else {
        vec![host_target.clone()]
    };
    ToolchainSnapshot {
        toolchain_installed: true,
        host_target,
        installed_targets,
    }
}

fn run_meta_lines(bin: &Path, args: &[&str], cwd: &Path, preserve_tc: bool) -> Vec<String> {
    let owned: Vec<String> = args.iter().map(|s| (*s).to_string()).collect();
    let spec = ExecSpec {
        bin,
        args: &owned,
        cwd,
        timeout: METADATA_PROBE_TIMEOUT,
        extra_env: &[],
        isolate_home: false,
        preserve_rustup_toolchain: preserve_tc,
    };
    match PreflightExec::run(&spec) {
        Ok(out) if !out.timed_out && out.exit_code == 0 => String::from_utf8_lossy(&out.stdout)
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .map(str::to_string)
            .collect(),
        _ => Vec::new(),
    }
}

fn list_rustup_toolchains(rustup: &Path, cwd: &Path) -> Vec<String> {
    run_meta_lines(rustup, &["toolchain", "list"], cwd, false)
}

fn list_rustup_targets(rustup: &Path, repo_root: &Path, preserve_tc: bool) -> Vec<String> {
    run_meta_lines(
        rustup,
        &["target", "list", "--installed"],
        repo_root,
        preserve_tc,
    )
}

fn probe_rustc_host(rustc: &Path, cwd: &Path, preserve_tc: bool) -> Option<String> {
    run_meta_lines(rustc, &["-vV"], cwd, preserve_tc)
        .into_iter()
        .find_map(|l| l.strip_prefix("host:").map(|h| h.trim().to_string()))
        .filter(|h| !h.is_empty())
}

fn read_toolchain_channel(repo_root: &Path) -> Option<String> {
    let toml_path = repo_root.join("rust-toolchain.toml");
    if is_regular_file(&toml_path) {
        let raw = fs::read_to_string(&toml_path).ok()?;
        return parse_toml(&raw)
            .ok()?
            .get("toolchain")
            .and_then(|t| t.get("channel"))
            .and_then(TomlValue::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
    }
    let legacy = repo_root.join("rust-toolchain");
    if is_regular_file(&legacy) {
        let raw = fs::read_to_string(&legacy).ok()?;
        let first = raw.lines().map(str::trim).find(|l| !l.is_empty())?;
        if !first.starts_with('[') {
            return Some(first.to_string());
        }
    }
    None
}

fn cargo_toml_is_workspace(path: &Path) -> bool {
    fs::read_to_string(path)
        .ok()
        .and_then(|raw| parse_toml(&raw).ok())
        .is_some_and(|val| val.get("workspace").is_some())
}

fn detect_embed_mode(repo_root: &Path) -> EmbedMode {
    if is_regular_file(&repo_root.join("conformance").join("core-stamps.txt"))
        && is_regular_file(&repo_root.join("tests").join("embed_ledger.rs"))
    {
        return EmbedMode::ConformanceLedger;
    }
    let mut dirs = Vec::new();
    let root_velum = repo_root.join("src").join("velum");
    if is_regular_dir(&root_velum) && is_regular_file(&root_velum.join("mod.rs")) {
        dirs.push(root_velum);
    }
    let crates_dir = repo_root.join("crates");
    if is_regular_dir(&crates_dir) {
        if let Ok(rd) = fs::read_dir(&crates_dir) {
            let mut kids: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
            kids.sort();
            for kid in kids.into_iter().filter(|k| is_regular_dir(k)) {
                let sub = kid.join("src").join("velum");
                if is_regular_dir(&sub) && is_regular_file(&sub.join("mod.rs")) {
                    dirs.push(sub);
                }
            }
        }
    }
    if dirs.is_empty() {
        EmbedMode::None
    } else {
        EmbedMode::VelumDirs(dirs)
    }
}

fn resolve_toolchain_bin(name: &str) -> Option<PathBuf> {
    if let Some(p) = resolve_command(name) {
        return Some(p);
    }
    let exe = if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_string()
    };
    let mut dirs = Vec::new();
    if let Some(ch) = env::var_os("CARGO_HOME").filter(|v| !v.is_empty()) {
        dirs.push(PathBuf::from(ch).join("bin"));
    }
    let hk = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    if let Some(h) = env::var_os(hk).filter(|v| !v.is_empty()) {
        dirs.push(PathBuf::from(h).join(".cargo").join("bin"));
    }
    dirs.into_iter()
        .map(|d| d.join(&exe))
        .find(|p| is_regular_file(p))
}

fn resolve_trusted_velum() -> Option<PathBuf> {
    if let Some(p) = resolve_trusted_sibling("velum") {
        return Some(p);
    }
    let ch = env::var_os("CARGO_HOME").filter(|v| !v.is_empty())?;
    let cand =
        PathBuf::from(ch)
            .join("bin")
            .join(if cfg!(windows) { "velum.exe" } else { "velum" });
    is_regular_file(&cand).then_some(cand)
}

fn host_os_label() -> &'static str {
    if cfg!(windows) {
        "windows"
    } else if cfg!(target_os = "macos") {
        "macos"
    } else if cfg!(target_os = "linux") {
        "linux"
    } else {
        env::consts::OS
    }
}

fn compile_time_host_target() -> String {
    if cfg!(all(target_os = "windows", target_env = "gnu")) {
        "x86_64-pc-windows-gnu"
    } else if cfg!(target_os = "windows") {
        "x86_64-pc-windows-msvc"
    } else if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        "aarch64-apple-darwin"
    } else if cfg!(target_os = "macos") {
        "x86_64-apple-darwin"
    } else if cfg!(all(target_os = "linux", target_arch = "aarch64")) {
        "aarch64-unknown-linux-gnu"
    } else {
        "x86_64-unknown-linux-gnu"
    }
    .to_string()
}

fn is_reparse_point(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        (meta.file_attributes() & 0x0400) != 0
    }
    #[cfg(not(windows))]
    {
        let _ = meta;
        false
    }
}

fn is_regular_file(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| !is_reparse_point(&m) && m.file_type().is_file())
}

fn is_regular_dir(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| !is_reparse_point(&m) && m.file_type().is_dir())
}
