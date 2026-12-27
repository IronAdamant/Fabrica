//! Read-only local cross-OS CI preflight executor (`PreflightRunner`).
//!
//! First principles: executes formatting (`fmt`), 3-OS cross-target linting
//! (`clippy -D warnings`), auto-detected Velum conformance (`embed`), clean-home
//! host tests (`test`), and optional Windows WSL2 Linux tests (`wsl`) with zero
//! silent installs, bounded wall-clock deadlines, and honest 5-state reporting.

use std::path::PathBuf;
use std::sync::Mutex;
use std::thread;
use std::time::{Duration, Instant};

use crate::preflight_exec::{CleanHomeGuard, ExecSpec, PreflightExec};
use crate::preflight_opts::PreflightCheck;
use crate::preflight_plan::{EmbedMode, PreflightPlan, RepoPlan};
pub use crate::preflight_report::{
    classify_clippy_failure, extract_diagnostic_line, parse_wsl_distro_list, PreflightEntry,
    PreflightReport, PreflightSummary, CLI_PREFLIGHT_MAX_BYTES,
};
use crate::preflight_report::{combined_output, is_missing_rustfmt};
use crate::velum::json::JsonValue;
use crate::velum::os_tools::{OsToolError, ToolLedgerState, ToolOutput};
use crate::velum::root::normalize_separators;

/// Executes a resolved [`PreflightPlan`] across one or more repositories.
pub struct PreflightRunner;

impl PreflightRunner {
    /// Runs every planned check within `plan.wait_ms` and returns a [`PreflightReport`].
    pub fn run(plan: &PreflightPlan) -> PreflightReport {
        let deadline = Instant::now()
            .checked_add(Duration::from_millis(plan.wait_ms))
            .unwrap_or_else(Instant::now);
        let per_repo: Vec<Vec<PreflightEntry>> = if plan.jobs <= 1 || plan.repos.len() <= 1 {
            plan.repos
                .iter()
                .map(|r| run_repo_checks(plan, r, deadline))
                .collect()
        } else {
            run_repos_bounded_parallel(plan, deadline)
        };
        PreflightReport::from_plan(plan, per_repo.into_iter().flatten().collect())
    }
}

#[derive(Clone, Copy)]
struct CheckCtx<'a> {
    repo: &'a RepoPlan,
    check: &'a str,
    target: &'a str,
}

impl<'a> CheckCtx<'a> {
    fn new(repo: &'a RepoPlan, check: &'a str, target: &'a str) -> Self {
        Self {
            repo,
            check,
            target,
        }
    }

    fn make(
        &self,
        st: ToolLedgerState,
        dur: u64,
        msg: &str,
        fix: Option<String>,
    ) -> PreflightEntry {
        PreflightEntry::new(&self.repo.name, self.check, self.target, st, dur, msg, fix)
    }

    fn pass(&self, dur: u64, msg: &str) -> PreflightEntry {
        self.make(ToolLedgerState::Pass, dur, msg, None)
    }

    fn fail(&self, dur: u64, msg: &str, fix: Option<String>) -> PreflightEntry {
        self.make(ToolLedgerState::Fail, dur, msg, fix)
    }

    fn missing(&self, dur: u64, msg: &str, fix: Option<String>) -> PreflightEntry {
        self.make(ToolLedgerState::NotInstalled, dur, msg, fix)
    }

    fn not_run(&self, dur: u64, msg: &str) -> PreflightEntry {
        self.make(ToolLedgerState::NotRun, dur, msg, None)
    }
}

fn run_repos_bounded_parallel(plan: &PreflightPlan, deadline: Instant) -> Vec<Vec<PreflightEntry>> {
    let next_idx = Mutex::new(0usize);
    let results: Mutex<Vec<Option<Vec<PreflightEntry>>>> = Mutex::new(vec![None; plan.repos.len()]);
    let workers = plan.jobs.min(plan.repos.len());
    thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| loop {
                let idx = {
                    let mut g = next_idx.lock().expect("lock index");
                    if *g >= plan.repos.len() {
                        return;
                    }
                    let cur = *g;
                    *g += 1;
                    cur
                };
                let entries = run_repo_checks(plan, &plan.repos[idx], deadline);
                results.lock().expect("lock results")[idx] = Some(entries);
            });
        }
    });
    results
        .into_inner()
        .expect("unwrap")
        .into_iter()
        .flatten()
        .collect()
}

fn run_repo_checks(
    plan: &PreflightPlan,
    repo: &RepoPlan,
    deadline: Instant,
) -> Vec<PreflightEntry> {
    let mut out = Vec::new();
    for &check in &plan.checks {
        let host_ctx = CheckCtx::new(repo, check.as_str(), &repo.host_target);
        if !repo.has_cargo_toml {
            out.push(host_ctx.not_run(0, "no Cargo.toml found in project root"));
            continue;
        }
        if !repo.toolchain_installed
            && !matches!(check, PreflightCheck::Embed | PreflightCheck::Wsl)
        {
            let ch = repo.toolchain_channel.as_deref().unwrap_or("pinned");
            let msg = format!("pinned toolchain '{ch}' is not installed");
            out.push(host_ctx.missing(0, &msg, Some(format!("rustup toolchain install {ch}"))));
            continue;
        }
        match check {
            PreflightCheck::Fmt => out.push(run_fmt_check(plan, host_ctx, deadline)),
            PreflightCheck::Clippy => {
                for target in &repo.resolved_targets {
                    let ctx = CheckCtx::new(repo, "clippy", target);
                    out.push(run_clippy_target(plan, ctx, deadline));
                }
            }
            PreflightCheck::Embed => out.push(run_embed_check(plan, host_ctx, deadline)),
            PreflightCheck::Test => out.push(run_test_check(plan, host_ctx, deadline)),
            PreflightCheck::Wsl => {
                out.push(run_wsl_check(
                    plan,
                    CheckCtx::new(repo, "wsl", "wsl-linux"),
                    deadline,
                ));
            }
        }
    }
    out
}

fn remaining_budget(deadline: Instant) -> Option<Duration> {
    let rem = deadline.saturating_duration_since(Instant::now());
    (!rem.is_zero()).then_some(rem)
}

fn run_cargo_step(
    plan: &PreflightPlan,
    ctx: CheckCtx<'_>,
    args: &[String],
    extra_env: &[(String, String)],
    isolate_home: bool,
    deadline: Instant,
) -> Result<(ToolOutput, u64), Box<PreflightEntry>> {
    let Some(cargo) = plan.cargo_bin.as_deref() else {
        return Err(Box::new(ctx.missing(
            0,
            "cargo executable not found",
            Some("install Rust toolchain".into()),
        )));
    };
    let Some(timeout) = remaining_budget(deadline) else {
        return Err(Box::new(ctx.not_run(0, "overall wait_ms budget exhausted")));
    };
    let started = Instant::now();
    let spec = ExecSpec {
        bin: cargo,
        args,
        cwd: &ctx.repo.root,
        timeout,
        extra_env,
        isolate_home,
        preserve_rustup_toolchain: ctx.repo.toolchain_channel.is_none(),
    };
    let res = PreflightExec::run(&spec);
    let dur = started.elapsed().as_millis() as u64;
    match res {
        Ok(o) if o.timed_out => Err(Box::new(ctx.fail(
            dur,
            &format!("cargo {} timed out", ctx.check),
            None,
        ))),
        Ok(o) => Ok((o, dur)),
        Err(e) => Err(Box::new(ctx.make(e.state, dur, &e.message, None))),
    }
}

fn run_fmt_check(plan: &PreflightPlan, ctx: CheckCtx<'_>, deadline: Instant) -> PreflightEntry {
    let mut args = vec!["fmt".to_string()];
    if ctx.repo.is_workspace {
        args.push("--all".into());
    }
    args.push("--check".into());
    let (o, dur) = match run_cargo_step(plan, ctx, &args, &[], false, deadline) {
        Ok(pair) => pair,
        Err(e) => return *e,
    };
    if o.exit_code == 0 {
        return ctx.pass(dur, "formatting clean");
    }
    let text = combined_output(&o.stdout, &o.stderr);
    if is_missing_rustfmt(&text) {
        let fix = if plan.has_rustup {
            "rustup component add rustfmt"
        } else {
            "pacman -S rust (or install rustfmt)"
        };
        return ctx.missing(dur, "rustfmt component not installed", Some(fix.into()));
    }
    let msg = extract_diagnostic_line(&text).unwrap_or_else(|| "formatting drift detected".into());
    ctx.fail(dur, &msg, Some("cargo fmt".into()))
}

fn run_clippy_target(plan: &PreflightPlan, ctx: CheckCtx<'_>, deadline: Instant) -> PreflightEntry {
    if !ctx.repo.installed_targets.iter().any(|t| t == ctx.target) {
        let fix = if plan.has_rustup {
            format!("rustup target add {}", ctx.target)
        } else {
            format!("install rustup and run: rustup target add {}", ctx.target)
        };
        let msg = format!("target '{}' is not installed", ctx.target);
        return ctx.missing(0, &msg, Some(fix));
    }
    let mut args = vec!["clippy".to_string()];
    if ctx.repo.is_workspace {
        args.push("--workspace".into());
    }
    if ctx.repo.has_cargo_lock {
        args.push("--locked".into());
    }
    args.extend(
        [
            "--all-targets",
            "--target",
            ctx.target,
            "--",
            "-D",
            "warnings",
        ]
        .into_iter()
        .map(str::to_string),
    );
    let (o, dur) = match run_cargo_step(plan, ctx, &args, &[], false, deadline) {
        Ok(pair) => pair,
        Err(e) => return *e,
    };
    if o.exit_code == 0 {
        return ctx.pass(dur, "clippy -D warnings clean");
    }
    let text = combined_output(&o.stdout, &o.stderr);
    let is_cross = ctx.target != ctx.repo.host_target;
    let (st, msg, fix) = classify_clippy_failure(&text, ctx.target, is_cross, plan.has_rustup);
    ctx.make(st, dur, &msg, fix)
}

fn run_embed_check(plan: &PreflightPlan, ctx: CheckCtx<'_>, deadline: Instant) -> PreflightEntry {
    match &ctx.repo.embed_mode {
        EmbedMode::None => ctx.not_run(0, "no velum embed"),
        EmbedMode::ConformanceLedger => {
            let mut args = vec!["test".to_string()];
            if ctx.repo.has_cargo_lock {
                args.push("--locked".into());
            }
            args.extend(["--test".into(), "embed_ledger".into()]);
            match run_cargo_step(plan, ctx, &args, &[], false, deadline) {
                Ok((o, dur)) if o.exit_code == 0 => {
                    ctx.pass(dur, "conformance embed_ledger verified")
                }
                Ok((o, dur)) => {
                    let msg = extract_diagnostic_line(&combined_output(&o.stdout, &o.stderr))
                        .unwrap_or_else(|| "embed_ledger test failed".into());
                    ctx.fail(
                        dur,
                        &msg,
                        Some("cargo test --locked --test embed_ledger".into()),
                    )
                }
                Err(e) => *e,
            }
        }
        EmbedMode::VelumDirs(dirs) => run_velum_embed_dirs(plan, ctx, dirs, deadline),
    }
}

fn run_velum_embed_dirs(
    plan: &PreflightPlan,
    ctx: CheckCtx<'_>,
    dirs: &[PathBuf],
    deadline: Instant,
) -> PreflightEntry {
    let Some(velum) = plan.velum_bin.as_deref() else {
        let fix = Some("cargo install --path <Velum> --locked".into());
        return ctx.missing(0, "trusted velum binary not found", fix);
    };
    let started = Instant::now();
    let mut labels = Vec::new();
    for dir in dirs {
        let Some(timeout) = remaining_budget(deadline) else {
            return ctx.not_run(
                started.elapsed().as_millis() as u64,
                "overall wait_ms budget exhausted",
            );
        };
        let rel = dir
            .strip_prefix(&ctx.repo.root)
            .map(normalize_separators)
            .unwrap_or_else(|_| normalize_separators(dir));
        let args = vec![
            "embed-check".into(),
            dir.to_string_lossy().into_owned(),
            "--json".into(),
        ];
        let spec = ExecSpec {
            bin: velum,
            args: &args,
            cwd: &ctx.repo.root,
            timeout,
            extra_env: &[],
            isolate_home: false,
            preserve_rustup_toolchain: false,
        };
        let res = PreflightExec::run(&spec);
        let dur = started.elapsed().as_millis() as u64;
        match parse_velum_result(res, &rel) {
            Ok(label) => labels.push(label),
            Err((st, msg, fix)) => return ctx.make(st, dur, &msg, fix),
        }
    }
    let dur = started.elapsed().as_millis() as u64;
    ctx.pass(dur, &format!("velum embed ok: {}", labels.join(", ")))
}

fn parse_velum_result(
    res: Result<ToolOutput, OsToolError>,
    rel: &str,
) -> Result<String, (ToolLedgerState, String, Option<String>)> {
    let o = res.map_err(|e| (e.state, e.message, None))?;
    if !o.timed_out && o.exit_code == 0 {
        if let Ok(val) = JsonValue::parse(String::from_utf8_lossy(&o.stdout).trim()) {
            if val.get("match").and_then(JsonValue::as_bool) != Some(true) {
                return Err((
                    ToolLedgerState::Fail,
                    format!("velum embed mismatch in {rel}"),
                    Some(format!("velum embed-check {rel}")),
                ));
            }
            let rv = val
                .get("release")
                .and_then(JsonValue::as_str)
                .unwrap_or("?");
            let kind = val
                .get("copy_kind")
                .and_then(JsonValue::as_str)
                .unwrap_or("copy");
            return Ok(format!("{rel} ({rv} {kind})"));
        }
        return Ok(rel.to_string());
    }
    let msg = extract_diagnostic_line(&combined_output(&o.stdout, &o.stderr))
        .unwrap_or_else(|| format!("velum embed-check failed for {rel}"));
    Err((
        ToolLedgerState::Fail,
        msg,
        Some(format!("velum embed-check {rel}")),
    ))
}

fn run_test_check(plan: &PreflightPlan, ctx: CheckCtx<'_>, deadline: Instant) -> PreflightEntry {
    let guard = if plan.clean_home {
        match CleanHomeGuard::create() {
            Ok(g) => Some(g),
            Err(e) => return ctx.fail(0, &e, None),
        }
    } else {
        None
    };
    let extra = guard
        .as_ref()
        .map(CleanHomeGuard::env_overrides)
        .unwrap_or_default();
    let mut args = vec!["test".to_string()];
    if ctx.repo.is_workspace {
        args.push("--workspace".into());
    }
    if ctx.repo.has_cargo_lock {
        args.push("--locked".into());
    }
    if plan.no_fail_fast {
        args.push("--no-fail-fast".into());
    }
    let step = run_cargo_step(plan, ctx, &args, &extra, plan.clean_home, deadline);
    drop(guard);
    match step {
        Ok((o, dur)) if o.exit_code == 0 => {
            let msg = if plan.clean_home {
                "clean-home tests passed"
            } else {
                "host tests passed"
            };
            ctx.pass(dur, msg)
        }
        Ok((o, dur)) => {
            let msg = extract_diagnostic_line(&combined_output(&o.stdout, &o.stderr))
                .unwrap_or_else(|| "cargo test failed".into());
            ctx.fail(dur, &msg, Some("cargo test --locked".into()))
        }
        Err(e) => *e,
    }
}

fn run_wsl_check(plan: &PreflightPlan, ctx: CheckCtx<'_>, deadline: Instant) -> PreflightEntry {
    if !cfg!(windows) {
        return ctx.make(
            ToolLedgerState::UnsupportedEnv,
            0,
            "WSL check is only supported on Windows hosts",
            None,
        );
    }
    let Some(wsl) = PreflightExec::resolve_wsl_exe() else {
        return ctx.missing(
            0,
            "wsl.exe not found in System32",
            Some("wsl --install -d Ubuntu".into()),
        );
    };
    let wsl_env = vec![("WSL_UTF8".to_string(), "1".to_string())];
    let Some(list_rem) = remaining_budget(deadline) else {
        return ctx.not_run(0, "overall wait_ms budget exhausted");
    };
    let distros = PreflightExec::list_wsl_distros(&wsl, &ctx.repo.root, list_rem, &wsl_env);
    if distros.is_empty() {
        return ctx.missing(
            0,
            "no WSL2 Linux distro installed",
            Some("wsl --install -d Ubuntu".into()),
        );
    }
    if let Some(ref want) = plan.wsl_distro {
        if !distros.iter().any(|d| d.eq_ignore_ascii_case(want)) {
            let msg = format!("WSL distro '{want}' not installed");
            return ctx.missing(0, &msg, Some(format!("wsl --install -d {want}")));
        }
    }
    let Some(timeout) = remaining_budget(deadline) else {
        return ctx.not_run(0, "overall wait_ms budget exhausted");
    };
    let mut args = Vec::new();
    if let Some(ref d) = plan.wsl_distro {
        args.extend(["-d".to_string(), d.clone()]);
    }
    let script = PreflightExec::build_wsl_test_script(
        ctx.repo.is_workspace,
        ctx.repo.has_cargo_lock,
        plan.no_fail_fast,
        plan.clean_home,
    );
    args.extend([
        "--".into(),
        "sh".into(),
        "-c".into(),
        script,
        "fabrica-wsl".into(),
        ctx.repo.root.to_string_lossy().into_owned(),
    ]);
    let started = Instant::now();
    let spec = ExecSpec {
        bin: &wsl,
        args: &args,
        cwd: &ctx.repo.root,
        timeout,
        extra_env: &wsl_env,
        isolate_home: false,
        preserve_rustup_toolchain: false,
    };
    let res = PreflightExec::run(&spec);
    let dur = started.elapsed().as_millis() as u64;
    match res {
        Ok(o) if o.timed_out => ctx.fail(dur, "WSL cargo test timed out", None),
        Ok(o) if o.exit_code == 0 => ctx.pass(dur, "WSL Linux cargo test passed"),
        Ok(o) if o.exit_code == 127 => ctx.missing(
            dur,
            "cargo not installed inside WSL distro",
            Some("install rustup/cargo inside WSL".into()),
        ),
        Ok(o) => {
            let msg = extract_diagnostic_line(&combined_output(&o.stdout, &o.stderr))
                .unwrap_or_else(|| format!("WSL cargo test exited {}", o.exit_code));
            ctx.fail(dur, &msg, None)
        }
        Err(e) => ctx.make(e.state, dur, &e.message, None),
    }
}
