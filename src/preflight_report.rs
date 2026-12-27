//! Structured preflight report model, compact JSON shaper, terminal table
//! formatter, and compiler/WSL diagnostic classifiers (`PreflightReport`).
//!
//! First principles: keeps 5-state `ToolLedgerState` aggregation, `failures[]`-first
//! compact JSON shaping (`velum::compact`), and pure diagnostic classification
//! cleanly separated from subprocess execution so every classifier is deterministic
//! and unit-testable across Windows, macOS, and Linux.

use crate::preflight_plan::PreflightPlan;
use crate::probe::ledger_state_upper;
use crate::velum::compact::{shape_json_items, truncate_utf8, CompactConfig};
use crate::velum::json::JsonValue;
use crate::velum::os_tools::ToolLedgerState;

/// Default CLI compact JSON budget for `fabrica preflight` (`<= 4 KiB`).
pub const CLI_PREFLIGHT_MAX_BYTES: usize = 4096;

/// Single `(repo, check, target)` verification result in the preflight ledger.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreflightEntry {
    pub repo: String,
    pub check: String,
    pub target: String,
    pub state: ToolLedgerState,
    pub duration_ms: u64,
    pub summary: String,
    pub fix: Option<String>,
}

impl PreflightEntry {
    /// Builds a bounded-summary ledger entry.
    pub fn new(
        repo: &str,
        check: &str,
        target: &str,
        state: ToolLedgerState,
        duration_ms: u64,
        summary: &str,
        fix: Option<String>,
    ) -> Self {
        Self {
            repo: repo.to_string(),
            check: check.to_string(),
            target: target.to_string(),
            state,
            duration_ms,
            summary: truncate_utf8(summary, 200).to_string(),
            fix,
        }
    }

    /// Serialises this ledger row (`with_duration = false` for compact `failures[]`).
    pub fn to_json(&self, with_duration: bool) -> JsonValue {
        let s = |v: &str| JsonValue::Str(v.to_string());
        let fix = self.fix.clone().map_or(JsonValue::Null, JsonValue::Str);
        let mut fields = vec![
            ("repo", s(&self.repo)),
            ("check", s(&self.check)),
            ("target", s(&self.target)),
            ("state", s(ledger_state_upper(self.state))),
        ];
        if with_duration {
            fields.push(("duration_ms", JsonValue::Int(self.duration_ms as i64)));
        }
        fields.push(("summary", s(&self.summary)));
        fields.push(("fix", fix));
        JsonValue::object(fields)
    }
}

/// Aggregated 5-state counts across a preflight run.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PreflightSummary {
    pub repos_checked: usize,
    pub pass: usize,
    pub fail: usize,
    pub not_installed: usize,
    pub unsupported_env: usize,
    pub not_run: usize,
}

impl PreflightSummary {
    /// Serialises summary counts matching the `fabrica preflight` JSON contract.
    pub fn to_json(&self) -> JsonValue {
        JsonValue::object(vec![
            ("repos_checked", JsonValue::Int(self.repos_checked as i64)),
            ("pass", JsonValue::Int(self.pass as i64)),
            ("fail", JsonValue::Int(self.fail as i64)),
            ("not_installed", JsonValue::Int(self.not_installed as i64)),
            (
                "unsupported_env",
                JsonValue::Int(self.unsupported_env as i64),
            ),
            ("not_run", JsonValue::Int(self.not_run as i64)),
        ])
    }
}

/// Complete report returned by `PreflightRunner::run`.
#[derive(Debug, Clone)]
pub struct PreflightReport {
    pub host_os: String,
    pub host_target: String,
    pub clean_home: bool,
    pub strict_targets: bool,
    pub summary: PreflightSummary,
    pub failures: Vec<PreflightEntry>,
    pub ledger: Vec<PreflightEntry>,
    pub skipped_repos: Vec<String>,
}

impl PreflightReport {
    /// Aggregates `ledger` entries into a complete 5-state [`PreflightReport`].
    pub fn from_plan(plan: &PreflightPlan, ledger: Vec<PreflightEntry>) -> Self {
        let mut summary = PreflightSummary {
            repos_checked: plan.repos.len(),
            ..Default::default()
        };
        let mut failures = Vec::new();
        for entry in &ledger {
            match entry.state {
                ToolLedgerState::Pass => summary.pass += 1,
                ToolLedgerState::Fail => {
                    summary.fail += 1;
                    failures.push(entry.clone());
                }
                ToolLedgerState::NotInstalled => {
                    summary.not_installed += 1;
                    if plan.strict_targets {
                        failures.push(entry.clone());
                    }
                }
                ToolLedgerState::UnsupportedEnv => summary.unsupported_env += 1,
                ToolLedgerState::NotRun => summary.not_run += 1,
            }
        }
        Self {
            host_os: plan.host_os.clone(),
            host_target: plan.host_target.clone(),
            clean_home: plan.clean_home,
            strict_targets: plan.strict_targets,
            summary,
            failures,
            ledger,
            skipped_repos: plan.skipped_repos.clone(),
        }
    }

    /// Returns the CLI exit code (`0` when clean; `1` on failures or strict missing targets).
    pub fn exit_code(&self) -> u8 {
        if self.summary.fail > 0 || (self.strict_targets && self.summary.not_installed > 0) {
            1
        } else {
            0
        }
    }

    /// Serialises the report using compact shaping (`failures[]` always first).
    pub fn to_shaped_json(&self, max_bytes: usize, verbose: bool, hint: &str) -> String {
        let s = |v: &str| JsonValue::Str(v.to_string());
        let failures: Vec<JsonValue> = self.failures.iter().map(|f| f.to_json(false)).collect();
        let base = vec![
            ("schema_version", JsonValue::Int(1)),
            ("tool", s("fabrica")),
            ("command", s("preflight")),
            ("host_os", s(&self.host_os)),
            ("host_target", s(&self.host_target)),
            ("clean_home", JsonValue::Bool(self.clean_home)),
            ("summary", self.summary.to_json()),
            ("failures", JsonValue::Array(failures)),
        ];
        let items: Vec<JsonValue> = self.ledger.iter().map(|e| e.to_json(true)).collect();
        let cfg = if verbose {
            CompactConfig::verbose()
        } else {
            CompactConfig::compact(max_bytes).with_hint(hint)
        };
        shape_json_items(base, "ledger", items, &cfg).serialized
    }

    /// Formats a concise human-readable terminal table.
    pub fn format_table(&self, verbose: bool) -> String {
        let mut out = format!(
            "preflight host={} ({}) repos={} pass={} fail={} not_installed={} unsupported_env={} not_run={}\n",
            self.host_os,
            self.host_target,
            self.summary.repos_checked,
            self.summary.pass,
            self.summary.fail,
            self.summary.not_installed,
            self.summary.unsupported_env,
            self.summary.not_run
        );
        for e in &self.ledger {
            if !verbose && e.state == ToolLedgerState::NotRun && self.summary.repos_checked > 1 {
                continue;
            }
            out.push_str(&format!(
                "  {:<18} {:<7} {:<26} {:<15} {:>5}ms  {}\n",
                e.repo,
                e.check,
                e.target,
                ledger_state_upper(e.state),
                e.duration_ms,
                e.summary
            ));
            if let Some(ref fix) = e.fix {
                out.push_str(&format!("    fix: {fix}\n"));
            }
        }
        out
    }
}

/// Parses non-empty distro names from decoded `wsl.exe --list --quiet` output.
pub fn parse_wsl_distro_list(decoded: &str) -> Vec<String> {
    decoded
        .lines()
        .map(|l| l.trim().trim_start_matches('\u{feff}'))
        .filter(|l| !l.is_empty())
        .map(str::to_string)
        .collect()
}

/// Classifies non-zero `cargo clippy` output into `NOT_INSTALLED`, `UNSUPPORTED_ENV`, or `FAIL`.
pub fn classify_clippy_failure(
    output: &str,
    target: &str,
    is_cross_target: bool,
    has_rustup: bool,
) -> (ToolLedgerState, String, Option<String>) {
    let lc = output.to_ascii_lowercase();
    if lc.contains("no such command: `clippy`")
        || lc.contains("no such command: 'clippy'")
        || (lc.contains("cargo-clippy") && lc.contains("is not installed"))
    {
        let fix = if has_rustup {
            "rustup component add clippy"
        } else {
            "pacman -S rust (or install clippy)"
        };
        return (
            ToolLedgerState::NotInstalled,
            "clippy component not installed".into(),
            Some(fix.into()),
        );
    }
    if lc.contains("can't find crate for `core`")
        || lc.contains("can't find crate for `std`")
        || lc.contains("target may not be installed")
    {
        let fix = if has_rustup {
            format!("rustup target add {target}")
        } else {
            format!("install rustup and run: rustup target add {target}")
        };
        return (
            ToolLedgerState::NotInstalled,
            format!("target '{target}' stdlib not installed"),
            Some(fix),
        );
    }
    if is_cross_target && looks_like_foreign_sdk_error(&lc) {
        let snippet = extract_diagnostic_line(output)
            .unwrap_or_else(|| format!("foreign C/SDK cross-compile unavailable for '{target}'"));
        return (ToolLedgerState::UnsupportedEnv, snippet, None);
    }
    let detail = extract_diagnostic_line(output)
        .unwrap_or_else(|| format!("clippy failed for target '{target}'"));
    (ToolLedgerState::Fail, detail, None)
}

/// Returns `true` when `cargo fmt --check` output reports missing `rustfmt`.
pub fn is_missing_rustfmt(output: &str) -> bool {
    let lc = output.to_ascii_lowercase();
    lc.contains("no such command: `fmt`")
        || lc.contains("no such command: 'fmt'")
        || (lc.contains("rustfmt") && lc.contains("not installed"))
}

fn looks_like_foreign_sdk_error(lc: &str) -> bool {
    let build_script = lc.contains("failed to run custom build command for");
    let foreign = lc.contains("pkg-config")
        || lc.contains("xcrun")
        || lc.contains("apple sdk")
        || lc.contains("openssl")
        || lc.contains("failed to find tool")
        || lc.contains("unable to find library");
    (build_script && foreign) || (lc.contains("linker `") && lc.contains("not found"))
}

/// Combines stderr and stdout into one diagnostic string.
pub fn combined_output(stdout: &[u8], stderr: &[u8]) -> String {
    let mut s = String::from_utf8_lossy(stderr).into_owned();
    if !stdout.is_empty() {
        if !s.is_empty() {
            s.push('\n');
        }
        s.push_str(&String::from_utf8_lossy(stdout));
    }
    s
}

/// Picks the most actionable single diagnostic line from compiler/test output.
pub fn extract_diagnostic_line(output: &str) -> Option<String> {
    let lines: Vec<&str> = output
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    let best = lines
        .iter()
        .copied()
        .find(|l| l.starts_with("Diff in "))
        .or_else(|| {
            lines
                .iter()
                .copied()
                .find(|l| l.starts_with("error:") || l.starts_with("error["))
        })
        .or_else(|| lines.iter().copied().find(|l| l.contains("FAILED")))
        .or_else(|| lines.first().copied())?;
    let clean: String = best.chars().filter(|c| !c.is_control()).collect();
    (!clean.is_empty()).then(|| truncate_utf8(&clean, 180).to_string())
}
