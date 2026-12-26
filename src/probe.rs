//! Read-only dual-scope `PATH` + user-local bin prober, `PATH` shadowing
//! detector, and 5-state `ToolLedgerState` builder (`ToolchainProber`).
//!
//! First principles: searches BOTH every `PATH` directory AND user-local bin
//! dirs (`~/.local/bin`, `~/.bin`, `~/.cargo/bin`, Python user `Scripts`),
//! skips broken symlinks without panicking, deduplicates by canonical target so
//! aliases do not cause false positives, flags genuine multi-binary shadowing,
//! and bounds every `--version` subprocess under `wait_ms`.

use std::collections::BTreeSet;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::catalog::{ToolCatalog, ToolSpec};
use crate::ecosystems::{RepoEcosystems, ResolvedRoot};
use crate::git_exec::GitExec;
use crate::path_guard::{
    is_executable_file, is_system_os_sg_path, is_unrelated_sg_probe, untrusted_probe_binary_reason,
};
use crate::velum::json::JsonValue;
use crate::velum::os_tools::ToolLedgerState;
use crate::velum::root::{normalize_separators, strip_verbatim_prefix};

/// Default overall synchronous deadline across all CLI `--version` probes.
pub const DEFAULT_WAIT_MS: u64 = 5_000;
/// Maximum per-probe wall-clock cap so one hung shim cannot exhaust the budget.
const PER_PROBE_CAP_MS: u64 = 1_500;
/// Maximum stdout/stderr bytes captured from a single `--version` probe.
const MAX_VERSION_BYTES: usize = 16 * 1024;

/// Converts `ToolLedgerState` into the uppercase spec token (`PASS | FAIL | ...`).
pub fn ledger_state_upper(state: ToolLedgerState) -> &'static str {
    match state {
        ToolLedgerState::Pass => "PASS",
        ToolLedgerState::Fail => "FAIL",
        ToolLedgerState::NotInstalled => "NOT_INSTALLED",
        ToolLedgerState::UnsupportedEnv => "UNSUPPORTED_ENV",
        ToolLedgerState::NotRun => "NOT_RUN",
    }
}

/// Injectable probing environment for deterministic host and unit testing.
#[derive(Debug, Clone)]
pub struct ProbeEnv {
    pub path_dirs: Vec<PathBuf>,
    pub user_local_dirs: Vec<PathBuf>,
    pub host_os: String,
    pub wait_ms: u64,
    pub probe_versions: bool,
}

impl ProbeEnv {
    /// Captures live `PATH` and standard user-local bin dirs from the host OS.
    pub fn from_host(wait_ms: u64) -> Self {
        let path_dirs = env::var_os("PATH")
            .map(|p| {
                env::split_paths(&p)
                    .filter(|d| !d.as_os_str().is_empty())
                    .collect()
            })
            .unwrap_or_default();
        let host_os = if cfg!(windows) {
            "windows"
        } else if cfg!(target_os = "macos") {
            "macos"
        } else {
            "linux"
        };
        Self {
            path_dirs,
            user_local_dirs: discover_user_local_dirs(),
            host_os: host_os.to_string(),
            wait_ms: wait_ms.clamp(100, 60_000),
            probe_versions: true,
        }
    }
}

/// Record of a tool whose binary resolves to two or more distinct executables.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShadowedTool {
    pub tool: String,
    pub active_path: String,
    pub all_paths: Vec<String>,
}

/// Probe outcome for a single cataloged developer CLI.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProbedTool {
    pub tool: String,
    pub stage: String,
    pub category: String,
    pub status: ToolLedgerState,
    pub version: Option<String>,
    pub active_path: Option<String>,
    pub all_paths: Vec<String>,
    pub path_shadowing: bool,
    pub channel_summary: String,
    pub spdx_license: String,
    pub license_category: String,
    pub offline_flags: Vec<String>,
    pub evidence: String,
}

impl ProbedTool {
    /// Serialises this ledger entry matching `spec-project.md` Section 8.2.
    pub fn to_json(&self) -> JsonValue {
        let opt = |v: &Option<String>| v.clone().map_or(JsonValue::Null, JsonValue::Str);
        let s = |v: &str| JsonValue::Str(v.to_string());
        let flags = self
            .offline_flags
            .iter()
            .cloned()
            .map(JsonValue::Str)
            .collect();
        JsonValue::object(vec![
            ("tool", s(&self.tool)),
            ("stage", s(&self.stage)),
            ("status", s(ledger_state_upper(self.status))),
            ("version", opt(&self.version)),
            ("active_path", opt(&self.active_path)),
            ("path_shadowing", JsonValue::Bool(self.path_shadowing)),
            ("offline_flags", JsonValue::Array(flags)),
            ("evidence", s(&self.evidence)),
        ])
    }
}

/// Complete read-only toolchain probe report for a repository and host workstation.
#[derive(Debug, Clone)]
pub struct ProbeReport {
    pub project_root: PathBuf,
    pub ecosystems: RepoEcosystems,
    pub searched_user_dirs: Vec<String>,
    pub shadowed_tools: Vec<ShadowedTool>,
    pub tool_ledger: Vec<ProbedTool>,
    pub all_catalog_results: Vec<ProbedTool>,
}

impl ProbeReport {
    /// Counts ledger entries across the 5 canonical `ToolLedgerState` buckets.
    pub fn summary_counts(&self) -> JsonValue {
        let mut c = [0i64; 5];
        for e in &self.tool_ledger {
            let idx = match e.status {
                ToolLedgerState::Pass => 0,
                ToolLedgerState::Fail => 1,
                ToolLedgerState::NotInstalled => 2,
                ToolLedgerState::UnsupportedEnv => 3,
                ToolLedgerState::NotRun => 4,
            };
            c[idx] += 1;
        }
        JsonValue::object(vec![
            ("pass", JsonValue::Int(c[0])),
            ("fail", JsonValue::Int(c[1])),
            ("not_installed", JsonValue::Int(c[2])),
            ("unsupported_env", JsonValue::Int(c[3])),
            ("not_run", JsonValue::Int(c[4])),
            ("shadowed", JsonValue::Int(self.shadowed_tools.len() as i64)),
        ])
    }

    /// Returns base JSON fields (excluding `tool_ledger`) for compact or verbose envelopes.
    pub fn base_json_fields(&self) -> Vec<(&'static str, JsonValue)> {
        let s = |v: &str| JsonValue::Str(v.to_string());
        let str_arr = |vals: &[String]| JsonValue::Array(vals.iter().map(|v| s(v)).collect());
        let eco_arr = self
            .ecosystems
            .ecosystems
            .iter()
            .map(|e| s(e.as_str()))
            .collect();
        let shadow_arr = self
            .shadowed_tools
            .iter()
            .map(|sh| {
                JsonValue::object(vec![
                    ("tool", s(&sh.tool)),
                    ("active_path", s(&sh.active_path)),
                    ("all_paths", str_arr(&sh.all_paths)),
                ])
            })
            .collect();
        vec![
            ("schema_version", JsonValue::Int(1)),
            ("tool", s("fabrica")),
            ("project_root", s(&normalize_separators(&self.project_root))),
            ("ecosystems", JsonValue::Array(eco_arr)),
            (
                "skipped_file_count",
                JsonValue::Int(self.ecosystems.skipped_file_count as i64),
            ),
            ("skipped_entries", str_arr(&self.ecosystems.skipped_entries)),
            ("symlink_escapes", str_arr(&self.ecosystems.symlink_escapes)),
            ("searched_user_dirs", str_arr(&self.searched_user_dirs)),
            ("shadowed_tools", JsonValue::Array(shadow_arr)),
            ("summary", self.summary_counts()),
        ]
    }
}

/// Read-only workstation & repository toolchain prober.
pub struct ToolchainProber<'a> {
    catalog: &'a ToolCatalog,
}

impl<'a> ToolchainProber<'a> {
    /// Creates a prober bound to an already-validated `ToolCatalog`.
    pub fn new(catalog: &'a ToolCatalog) -> Self {
        Self { catalog }
    }

    /// Executes a complete read-only probe across `PATH` and user-local bin dirs.
    pub fn probe(
        &self,
        resolved: &ResolvedRoot,
        allow_home_root: bool,
        probe_env: &ProbeEnv,
    ) -> Result<ProbeReport, String> {
        let ecosystems = RepoEcosystems::detect(resolved, allow_home_root)?;
        let search_dirs: Vec<PathBuf> = probe_env
            .path_dirs
            .iter()
            .chain(probe_env.user_local_dirs.iter())
            .cloned()
            .collect();
        let deadline = Instant::now()
            .checked_add(Duration::from_millis(probe_env.wait_ms.min(86_400_000)))
            .unwrap_or_else(Instant::now);
        let safe_env = GitExec::probe_env_allowlist();
        let env_refs: Vec<(&str, &str)> = safe_env
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_str()))
            .collect();

        let mut indices: Vec<usize> = (0..self.catalog.tools().len()).collect();
        indices.sort_by_key(|&i| {
            let t = &self.catalog.tools()[i];
            let prio = if t.is_universal() {
                0usize
            } else if t.matches_ecosystems(&ecosystems.ecosystems) {
                1
            } else {
                2
            };
            (prio, i)
        });

        let mut results_by_idx: Vec<Option<ProbedTool>> = vec![None; self.catalog.tools().len()];
        for idx in indices {
            let spec = &self.catalog.tools()[idx];
            results_by_idx[idx] = Some(probe_single_tool(
                spec,
                &search_dirs,
                probe_env,
                &resolved.root,
                deadline,
                &env_refs,
            ));
        }

        let all_catalog_results: Vec<ProbedTool> = results_by_idx.into_iter().flatten().collect();
        let mut shadowed_tools = Vec::new();
        let mut tool_ledger = Vec::new();
        for (spec, probed) in self.catalog.tools().iter().zip(all_catalog_results.iter()) {
            if let (true, Some(active)) = (probed.path_shadowing, &probed.active_path) {
                shadowed_tools.push(ShadowedTool {
                    tool: probed.tool.clone(),
                    active_path: active.clone(),
                    all_paths: probed.all_paths.clone(),
                });
            }
            if spec.matches_ecosystems(&ecosystems.ecosystems)
                || probed.path_shadowing
                || probed.status == ToolLedgerState::Pass
            {
                tool_ledger.push(probed.clone());
            }
        }

        Ok(ProbeReport {
            project_root: resolved.root.clone(),
            ecosystems,
            searched_user_dirs: probe_env
                .user_local_dirs
                .iter()
                .map(|p| normalize_separators(p))
                .collect(),
            shadowed_tools,
            tool_ledger,
            all_catalog_results,
        })
    }
}

fn discover_user_local_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    let home = env::var_os("USERPROFILE")
        .or_else(|| env::var_os("HOME"))
        .map(PathBuf::from);
    if let Some(h) = home {
        dirs.extend([h.join(".local/bin"), h.join(".bin"), h.join(".cargo/bin")]);
        #[cfg(target_os = "macos")]
        if let Ok(entries) = fs::read_dir(h.join("Library/Python")) {
            dirs.extend(
                entries
                    .flatten()
                    .map(|e| e.path().join("bin"))
                    .filter(|p| p.is_dir()),
            );
        }
    }
    if let Some(appdata) = env::var_os("APPDATA") {
        let py_root = PathBuf::from(appdata).join("Python");
        if let Ok(entries) = fs::read_dir(&py_root) {
            dirs.extend(
                entries
                    .flatten()
                    .map(|e| e.path().join("Scripts"))
                    .filter(|p| p.is_dir()),
            );
        }
        dirs.push(py_root.join("Scripts"));
    }
    dirs
}

/// Per-command-name executable discovery preventing false alias shadowing.
struct FoundBinaries {
    active_path: Option<String>,
    all_paths: Vec<String>,
    path_shadowing: bool,
}

fn find_all_executables(
    tool_name: &str,
    binaries: &[String],
    search_dirs: &[PathBuf],
) -> FoundBinaries {
    let mut first_active: Option<String> = None;
    let mut first_paths: Vec<String> = Vec::new();
    let mut shadowed_paths: Vec<String> = Vec::new();

    for bin in binaries {
        if bin.is_empty() || bin.contains('\0') {
            continue;
        }
        let mut per_name = Vec::new();
        let mut seen_canon = BTreeSet::new();
        for dir in search_dirs.iter().filter(|d| d.is_dir()) {
            for cand in executable_candidates(dir, bin) {
                if is_system_os_sg_path(tool_name, bin, &cand) {
                    continue;
                }
                let Ok(sym) = fs::symlink_metadata(&cand) else {
                    continue;
                };
                if (sym.file_type().is_symlink() && fs::metadata(&cand).is_err())
                    || !is_executable_file(&cand)
                {
                    continue;
                }
                if seen_canon.insert(canonical_dedup_key(&cand)) {
                    per_name.push(normalize_separators(&cand));
                }
            }
        }
        if first_active.is_none() && !per_name.is_empty() {
            first_active = per_name.first().cloned();
            first_paths = per_name.clone();
        }
        if per_name.len() >= 2 && shadowed_paths.is_empty() {
            shadowed_paths = per_name;
        }
    }

    let (active_path, all_paths, path_shadowing) = if !shadowed_paths.is_empty() {
        (shadowed_paths.first().cloned(), shadowed_paths, true)
    } else {
        (first_active, first_paths, false)
    };
    FoundBinaries {
        active_path,
        all_paths,
        path_shadowing,
    }
}

#[cfg(windows)]
fn has_windows_exe_ext(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| {
        matches!(
            e.to_ascii_lowercase().as_str(),
            "exe" | "cmd" | "bat" | "com"
        )
    })
}

fn executable_candidates(dir: &Path, bin: &str) -> Vec<PathBuf> {
    #[cfg(windows)]
    {
        if has_windows_exe_ext(Path::new(bin)) {
            return vec![dir.join(bin)];
        }
        [".exe", ".cmd", ".bat", ".com"]
            .iter()
            .map(|ext| dir.join(format!("{bin}{ext}")))
            .collect()
    }
    #[cfg(not(windows))]
    {
        vec![dir.join(bin)]
    }
}

fn canonical_dedup_key(path: &Path) -> String {
    let resolved = fs::canonicalize(path)
        .map(|p| strip_verbatim_prefix(&p))
        .unwrap_or_else(|_| strip_verbatim_prefix(path));
    let norm = normalize_separators(&resolved);
    if cfg!(windows) {
        norm.to_ascii_lowercase()
    } else {
        norm
    }
}

fn probe_single_tool(
    spec: &ToolSpec,
    search_dirs: &[PathBuf],
    probe_env: &ProbeEnv,
    project_root: &Path,
    deadline: Instant,
    env_allowlist: &[(&str, &str)],
) -> ProbedTool {
    let mut rec = ProbedTool {
        tool: spec.name.clone(),
        stage: spec.stage.clone(),
        category: spec.category.clone(),
        status: ToolLedgerState::NotInstalled,
        version: None,
        active_path: None,
        all_paths: Vec::new(),
        path_shadowing: false,
        channel_summary: spec.channel_summary.clone(),
        spdx_license: spec.spdx_license.clone(),
        license_category: spec.license_category.clone(),
        offline_flags: spec.offline_flags.clone(),
        evidence: String::new(),
    };
    if !spec.supports_os(&probe_env.host_os) {
        rec.status = ToolLedgerState::UnsupportedEnv;
        rec.evidence = format!("unsupported on host OS '{}'", probe_env.host_os);
        return rec;
    }
    let found = find_all_executables(&spec.name, &spec.binaries, search_dirs);
    rec.all_paths = found.all_paths;
    rec.path_shadowing = found.path_shadowing;
    let Some(active) = found.active_path else {
        rec.evidence = "not found in PATH or user-local bin dirs".to_string();
        return rec;
    };
    rec.active_path = Some(active.clone());
    if !probe_env.probe_versions {
        rec.status = ToolLedgerState::Pass;
        rec.evidence = if rec.path_shadowing {
            format!(
                "found {} distinct binaries (PATH shadowing)",
                rec.all_paths.len()
            )
        } else {
            "executable found (version probe disabled)".to_string()
        };
        return rec;
    }

    let remaining = deadline.saturating_duration_since(Instant::now());
    if remaining.is_zero() {
        rec.status = ToolLedgerState::NotRun;
        rec.evidence = "overall wait_ms budget exhausted before version probe".to_string();
        return rec;
    }

    let timeout = remaining.min(Duration::from_millis(PER_PROBE_CAP_MS));
    if let Some(reason) = untrusted_probe_binary_reason(&spec.name, &active, project_root) {
        rec.status = ToolLedgerState::Fail;
        rec.evidence = reason;
        return rec;
    }
    let base_args: Vec<&str> = spec.version_args.iter().map(String::as_str).collect();
    let probe_res = match GitExec::run_version_probe(
        &spec.name,
        &active,
        &base_args,
        timeout,
        MAX_VERSION_BYTES,
        env_allowlist,
    ) {
        Ok(r) => r,
        Err(why) => {
            rec.status = ToolLedgerState::Fail;
            rec.evidence = why.to_string();
            return rec;
        }
    };
    match probe_res {
        Ok(out) if out.timed_out => {
            rec.status = ToolLedgerState::Fail;
            rec.evidence = "version probe timed out within bounded wait_ms".to_string();
        }
        Ok(out) => {
            let ver = extract_version_line(&out.stdout, &out.stderr);
            if is_unrelated_sg_probe(&spec.name, &active, out.exit_code, ver.as_deref()) {
                rec.active_path = None;
                rec.all_paths.clear();
                rec.path_shadowing = false;
                rec.evidence = "ignored unrelated 'sg' executable (not ast-grep)".to_string();
                return rec;
            }
            rec.version = ver;
            if out.exit_code == 0 {
                rec.status = ToolLedgerState::Pass;
                rec.evidence = if rec.path_shadowing {
                    format!(
                        "PATH shadowing: {} distinct executables",
                        rec.all_paths.len()
                    )
                } else {
                    "verified via bounded version probe".to_string()
                };
            } else {
                rec.status = ToolLedgerState::Fail;
                rec.evidence = format!("version probe exited with code {}", out.exit_code);
            }
        }
        Err(err) => {
            rec.status = err.state;
            rec.evidence = err.message;
        }
    }
    rec
}

fn extract_version_line(stdout: &[u8], stderr: &[u8]) -> Option<String> {
    let raw = if !stdout.is_empty() { stdout } else { stderr };
    let text = String::from_utf8_lossy(raw);
    let line = text.lines().map(str::trim).find(|l| !l.is_empty())?;
    let clean: String = line.chars().filter(|c| !c.is_control()).take(80).collect();
    (!clean.is_empty()).then_some(clean)
}
