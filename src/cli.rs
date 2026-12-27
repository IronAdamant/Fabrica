//! CLI flag parser, subcommand dispatcher, and compact JSON output shaper (`CliRunner`).
//!
//! Exit codes:
//! - `0`: success, help, or version displayed
//! - `1`: policy/security refusal (`$HOME`/root, non-TTY/agent-env/dirty-tree on
//!   `provision`, symlink/escape/write failure on `baseline` or `audit`)
//! - `2`: CLI usage error or unexpected I/O failure

use std::env;
use std::io::{self, Write};
use std::path::PathBuf;

use crate::audit::SecOpsAuditor;
use crate::baseline::{BaselineManager, BaselineMode};
use crate::catalog::ToolCatalog;
use crate::ecosystems::{resolve_project_root, ResolvedRoot};
use crate::preflight::{PreflightRunner, CLI_PREFLIGHT_MAX_BYTES};
use crate::preflight_opts::PreflightOptions;
use crate::preflight_plan::PreflightPlan;
use crate::probe::{ledger_state_upper, ProbeEnv, ToolchainProber, DEFAULT_WAIT_MS};
use crate::provision::{InteractiveProvisioner, ProvisionEnv, ProvisionRequest};
use crate::ready::ReadyProbe;
use crate::velum::compact::{
    shape_json_items, shape_json_object, CompactConfig, DEFAULT_MAX_BYTES,
};
use crate::velum::json::JsonValue;

/// Top-level CLI runner for the `fabrica` binary.
pub struct CliRunner;

#[derive(Debug)]
struct ParsedFlags {
    help: bool,
    project_root: Option<PathBuf>,
    allow_home_root: bool,
    wait_ms: u64,
    verbose: bool,
    json: bool,
    out_md: Option<PathBuf>,
    out_csv: Option<PathBuf>,
    check: bool,
    apply_missing: bool,
    categories: Vec<String>,
    dry_run: bool,
}

impl Default for ParsedFlags {
    fn default() -> Self {
        Self {
            help: false,
            project_root: None,
            allow_home_root: false,
            wait_ms: DEFAULT_WAIT_MS,
            verbose: false,
            json: false,
            out_md: None,
            out_csv: None,
            check: false,
            apply_missing: false,
            categories: Vec::new(),
            dry_run: false,
        }
    }
}

impl CliRunner {
    /// Entrypoint parsing `std::env::args().skip(1)` and returning the process exit code.
    pub fn run_env() -> u8 {
        let args: Vec<String> = env::args().skip(1).collect();
        let mut stdout = io::stdout().lock();
        let mut stderr = io::stderr().lock();
        Self::run_with_io(&args, &mut stdout, &mut stderr)
    }

    /// Executes CLI subcommand dispatch against explicit writers (deterministic for tests).
    pub fn run_with_io<W1: Write, W2: Write>(args: &[String], out: &mut W1, err: &mut W2) -> u8 {
        if args.is_empty() || matches!(args[0].as_str(), "-h" | "--help" | "help") {
            let _ = write!(out, "{}", HELP_TEXT);
            return 0;
        }
        if matches!(args[0].as_str(), "-V" | "--version") {
            let _ = writeln!(out, "fabrica {}", env!("CARGO_PKG_VERSION"));
            return 0;
        }

        let sub = args[0].as_str();
        if sub == "preflight" {
            return run_preflight(&args[1..], out, err);
        }
        let flags = match parse_flags(sub, &args[1..]) {
            Ok(f) => f,
            Err(e) => {
                let _ = writeln!(err, "error: {e}");
                return 2;
            }
        };
        if flags.help {
            let _ = write!(out, "{}", HELP_TEXT);
            return 0;
        }

        match sub {
            "ready" => run_ready(&flags, out, err),
            "probe" => run_probe(&flags, out, err),
            "audit" => run_audit(&flags, out, err),
            "baseline" => run_baseline(&flags, out, err),
            "provision" => run_provision(&flags, out, err),
            other => {
                let _ = writeln!(err, "error: unknown subcommand '{other}' (try --help)");
                2
            }
        }
    }
}

fn parse_flags(sub: &str, args: &[String]) -> Result<ParsedFlags, String> {
    if !matches!(sub, "ready" | "probe" | "audit" | "baseline" | "provision") {
        return Err(format!("unknown subcommand '{sub}' (try --help)"));
    }
    let mut f = ParsedFlags::default();
    let mut i = 0;
    while i < args.len() {
        let arg = args[i].as_str();
        match arg {
            "-h" | "--help" => f.help = true,
            "--project-root" => {
                i += 1;
                f.project_root = Some(PathBuf::from(next_val(args, i, "--project-root")?));
            }
            "--allow-home-root" => f.allow_home_root = true,
            "--wait-ms" => {
                i += 1;
                let raw = next_val(args, i, "--wait-ms")?;
                f.wait_ms = raw
                    .parse::<u64>()
                    .map_err(|_| format!("invalid --wait-ms integer '{raw}'"))?;
            }
            "--verbose" => f.verbose = true,
            "--json" => f.json = true,
            "--out-md" if sub == "audit" => {
                i += 1;
                f.out_md = Some(PathBuf::from(next_val(args, i, "--out-md")?));
            }
            "--out-csv" if sub == "audit" => {
                i += 1;
                f.out_csv = Some(PathBuf::from(next_val(args, i, "--out-csv")?));
            }
            "--check" if sub == "baseline" => f.check = true,
            "--apply-missing" if sub == "baseline" => f.apply_missing = true,
            "--category" if sub == "provision" => {
                i += 1;
                f.categories
                    .push(next_val(args, i, "--category")?.to_string());
            }
            "--dry-run" if sub == "provision" => f.dry_run = true,
            other => return Err(format!("unknown flag '{other}' for {sub}")),
        }
        i += 1;
    }
    Ok(f)
}

fn next_val<'a>(args: &'a [String], idx: usize, flag: &str) -> Result<&'a str, String> {
    args.get(idx)
        .map(String::as_str)
        .ok_or_else(|| format!("missing value for {flag}"))
}

fn compact_config(verbose: bool) -> CompactConfig {
    if verbose {
        CompactConfig::verbose()
    } else {
        CompactConfig::compact(DEFAULT_MAX_BYTES).with_hint("Pass --verbose for full output.")
    }
}

fn resolve_and_catalog(flags: &ParsedFlags) -> Result<(ResolvedRoot, ToolCatalog), String> {
    let resolved =
        resolve_project_root(flags.project_root.as_deref(), flags.allow_home_root, false)?;
    let catalog = ToolCatalog::load()?;
    Ok((resolved, catalog))
}

fn run_ready<W1: Write, W2: Write>(flags: &ParsedFlags, out: &mut W1, err: &mut W2) -> u8 {
    match ReadyProbe::check(flags.project_root.as_deref(), flags.allow_home_root) {
        Ok(report) => {
            if flags.json {
                let shaped = shape_json_object(report.to_json(), &compact_config(flags.verbose));
                let _ = writeln!(out, "{}", shaped.serialized);
            } else {
                let _ = writeln!(out, "{}", report.envelope.to_compact_line());
            }
            u8::from(report.envelope.health.is_error())
        }
        Err(e) => {
            if flags.json {
                let mut env = crate::velum::health::ReadyEnvelope::new(
                    "fabrica",
                    env!("CARGO_PKG_VERSION"),
                    crate::velum::health::HealthState::Error,
                    e.clone(),
                )
                .with_state("error")
                .to_json();
                env.set_key("schema_version", JsonValue::Int(1));
                env.set_key("error", JsonValue::Str(e));
                let _ = writeln!(out, "{}", env.to_json_string());
            } else {
                let _ = writeln!(err, "refused: {e}");
            }
            1
        }
    }
}

fn run_probe<W1: Write, W2: Write>(flags: &ParsedFlags, out: &mut W1, err: &mut W2) -> u8 {
    let (resolved, catalog) = match resolve_and_catalog(flags) {
        Ok(pair) => pair,
        Err(e) => {
            let _ = writeln!(err, "refused: {e}");
            return 1;
        }
    };
    let report = match ToolchainProber::new(&catalog).probe(
        &resolved,
        flags.allow_home_root,
        &ProbeEnv::from_host(flags.wait_ms),
    ) {
        Ok(r) => r,
        Err(e) => {
            let _ = writeln!(err, "error: {e}");
            return 1;
        }
    };

    if flags.json {
        let items: Vec<JsonValue> = report.tool_ledger.iter().map(|t| t.to_json()).collect();
        let shaped = shape_json_items(
            report.base_json_fields(),
            "tool_ledger",
            items,
            &compact_config(flags.verbose),
        );
        let _ = writeln!(out, "{}", shaped.serialized);
    } else {
        let ecos: Vec<&str> = report
            .ecosystems
            .ecosystems
            .iter()
            .map(|e| e.as_str())
            .collect();
        let _ = writeln!(
            out,
            "ecosystems={} shadowed={} tools={}",
            ecos.join(","),
            report.shadowed_tools.len(),
            report.tool_ledger.len()
        );
        for item in &report.tool_ledger {
            let _ = writeln!(
                out,
                "  {:<15} {:<15} shadow={:<5} {}",
                item.tool,
                ledger_state_upper(item.status),
                item.path_shadowing,
                item.version.as_deref().unwrap_or("-")
            );
        }
    }
    0
}

fn run_audit<W1: Write, W2: Write>(flags: &ParsedFlags, out: &mut W1, err: &mut W2) -> u8 {
    let (resolved, catalog) = match resolve_and_catalog(flags) {
        Ok(pair) => pair,
        Err(e) => {
            let _ = writeln!(err, "refused: {e}");
            return 1;
        }
    };
    let probe = match ToolchainProber::new(&catalog).probe(
        &resolved,
        flags.allow_home_root,
        &ProbeEnv::from_host(flags.wait_ms),
    ) {
        Ok(p) => p,
        Err(e) => {
            let _ = writeln!(err, "error: {e}");
            return 1;
        }
    };
    let audit = SecOpsAuditor::build(&probe);

    if let Some(ref md_path) = flags.out_md {
        if let Err(e) = SecOpsAuditor::write_report_file(&resolved.root, md_path, &audit.markdown) {
            let _ = writeln!(err, "refused: {e}");
            return 1;
        }
    }
    if let Some(ref csv_path) = flags.out_csv {
        if let Err(e) = SecOpsAuditor::write_report_file(&resolved.root, csv_path, &audit.csv) {
            let _ = writeln!(err, "refused: {e}");
            return 1;
        }
    }

    if flags.json {
        let items: Vec<JsonValue> = audit.rows.iter().map(|r| r.to_json()).collect();
        let shaped = shape_json_items(
            audit.base_json_fields(flags.verbose),
            "rows",
            items,
            &compact_config(flags.verbose),
        );
        let _ = writeln!(out, "{}", shaped.serialized);
    } else {
        let _ = write!(out, "{}", audit.markdown);
    }
    0
}

fn run_baseline<W1: Write, W2: Write>(flags: &ParsedFlags, out: &mut W1, err: &mut W2) -> u8 {
    let mode = match (flags.check, flags.apply_missing) {
        (true, false) => BaselineMode::Check,
        (false, true) => BaselineMode::ApplyMissing,
        _ => {
            let _ = writeln!(
                err,
                "error: baseline requires exactly one of --check or --apply-missing"
            );
            return 2;
        }
    };
    let resolved =
        match resolve_project_root(flags.project_root.as_deref(), flags.allow_home_root, false) {
            Ok(r) => r,
            Err(e) => {
                let _ = writeln!(err, "refused: {e}");
                return 1;
            }
        };
    let report = match BaselineManager::new().run(&resolved, flags.allow_home_root, mode) {
        Ok(r) => r,
        Err(e) => {
            let _ = writeln!(err, "refused: {e}");
            return 1;
        }
    };
    if flags.json {
        let shaped = shape_json_object(report.to_json(), &compact_config(flags.verbose));
        let _ = writeln!(out, "{}", shaped.serialized);
    } else {
        for f in &report.files {
            let _ = writeln!(out, "{:<22} {:<45} {}", f.status, f.path, f.reason);
        }
        if let Some(ref g) = report.brownfield_guidance {
            let _ = writeln!(out, "guidance: {g}");
        }
    }
    0
}

fn run_preflight<W1: Write, W2: Write>(args: &[String], out: &mut W1, err: &mut W2) -> u8 {
    let opts = match PreflightOptions::parse_cli(args) {
        Ok(o) => o,
        Err(e) => {
            let _ = writeln!(err, "error: {e}");
            return 2;
        }
    };
    if opts.help {
        let _ = write!(out, "{}", PREFLIGHT_HELP_TEXT);
        return 0;
    }
    let plan = match PreflightPlan::build(&opts) {
        Ok(p) => p,
        Err(e) => {
            let _ = writeln!(err, "refused: {e}");
            return 1;
        }
    };
    let report = PreflightRunner::run(&plan);
    if opts.json {
        let serialized = report.to_shaped_json(
            CLI_PREFLIGHT_MAX_BYTES,
            opts.verbose,
            "Pass --verbose for full output.",
        );
        let _ = writeln!(out, "{serialized}");
    } else {
        let _ = write!(out, "{}", report.format_table(opts.verbose));
    }
    report.exit_code()
}

fn run_provision<W1: Write, W2: Write>(flags: &ParsedFlags, out: &mut W1, err: &mut W2) -> u8 {
    let catalog = match ToolCatalog::load() {
        Ok(c) => c,
        Err(e) => {
            let _ = writeln!(err, "error: {e}");
            return 1;
        }
    };
    let req = ProvisionRequest {
        project_root: flags.project_root.clone(),
        allow_home_root: flags.allow_home_root,
        categories: flags.categories.clone(),
    };
    let prov_env = ProvisionEnv::from_host(flags.dry_run);
    let mut stdin = io::stdin().lock();
    match InteractiveProvisioner::new(&catalog).run(&req, &prov_env, &mut stdin, out) {
        Ok(outcome) => {
            if outcome.cancelled {
                let _ = writeln!(out, "provision cancelled by operator (zero changes made).");
            } else {
                let _ = writeln!(
                    out,
                    "provision complete ({} steps, dry_run={}).",
                    outcome.steps.len(),
                    outcome.dry_run
                );
            }
            0
        }
        Err(e) => {
            let _ = writeln!(err, "refused: {e}");
            1
        }
    }
}

const HELP_TEXT: &str = "\
fabrica - Declarative offline toolchain provisioner, baseline manager, and SecOps/SPDX auditor

USAGE:
  fabrica <SUBCOMMAND> [OPTIONS]

SUBCOMMANDS:
  ready      Report 5-state HealthState and embedded catalog/ecosystem readiness
  probe      Read-only ecosystem scan, PATH + user-local bin prober, and shadow detector
  audit      Generate 1-to-1 SecOps + SPDX Markdown report and RFC 4180 CSV sidecar
  baseline   Check (--check) or atomically create missing (--apply-missing) greenfield configs
  provision  Interactive-TTY human-only native package provisioner (refuses agent sessions)
  preflight  Read-only local cross-OS CI checker (fmt, 3-OS clippy, embed, clean-home test, wsl)

COMMON OPTIONS:
  --project-root <PATH>  Target repository root (refuses $HOME/roots unless --allow-home-root)
  --allow-home-root      Explicit override permitting $HOME or filesystem root
  --wait-ms <MS>         Bounded synchronous probe deadline in milliseconds (default: 5000)
  --json                 Emit structured RFC 8259 JSON (compact <=2 KiB by default)
  --verbose              Disable compact output truncation
  -h, --help             Show this help message
  -V, --version          Print version
";

const PREFLIGHT_HELP_TEXT: &str = "\
fabrica preflight - Local cross-OS CI checker (Windows / macOS / Linux)

USAGE:
  fabrica preflight [OPTIONS]

OPTIONS:
  --project-root <PATH>   Single target repository root (default: cwd)
  --workspace-dir <PATH>  Parent directory of child Rust git repositories
  --repos <LIST>          Comma-separated repo filter (requires --workspace-dir)
  --checks <LIST>         fmt,clippy,embed,test,wsl (default: fmt,clippy,embed,test)
  --targets <LIST>        windows,macos,linux or rustc triples (default: all 3 OSes)
  --clean-home            Isolate HOME/USERPROFILE/XDG dirs during cargo test (default)
  --no-clean-home         Run cargo test with host HOME/USERPROFILE
  --wsl                   Also run Linux cargo test inside WSL2 (Windows host only)
  --wsl-distro <NAME>     Named WSL2 distro for --wsl
  --strict-targets        Exit 1 if any check reports NOT_INSTALLED
  --no-fail-fast          Pass --no-fail-fast to cargo test
  --jobs <N>              Max concurrent repos (1..=4, default: 1)
  --wait-ms <MS>          Overall bounded wall-clock budget in ms (default: 300000)
  --allow-home-root       Explicit override permitting $HOME or filesystem root
  --json                  Emit structured RFC 8259 JSON (compact <=4 KiB by default)
  --verbose               Disable compact output truncation
  -h, --help              Show this help message
";
