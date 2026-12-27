//! CLI and strictly read-only MCP options parser for `fabrica preflight` (`PreflightOptions`).
//!
//! First principles: validates every flag, target triple token, WSL distro name,
//! concurrency cap, and deadline budget before any filesystem or subprocess work
//! begins, while physically restricting the MCP surface to read-only static
//! checks (`fmt`, `clippy`, `embed`) with `additionalProperties: false`.

use std::path::PathBuf;

use crate::velum::json::JsonValue;

/// Default bounded overall wall-clock budget for CLI `fabrica preflight` (5 min).
pub const DEFAULT_PREFLIGHT_CLI_WAIT_MS: u64 = 300_000;
/// Default bounded overall wall-clock budget for read-only MCP `fabrica_preflight` (60 s).
pub const DEFAULT_PREFLIGHT_MCP_WAIT_MS: u64 = 60_000;
/// Maximum bounded wall-clock budget permitted for MCP `fabrica_preflight` (120 s).
pub const MAX_PREFLIGHT_MCP_WAIT_MS: u64 = 120_000;
/// Maximum bounded wall-clock budget permitted for CLI `fabrica preflight` (60 min).
pub const MAX_PREFLIGHT_CLI_WAIT_MS: u64 = 3_600_000;

/// Individual check stage supported by `fabrica preflight`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PreflightCheck {
    Fmt,
    Clippy,
    Embed,
    Test,
    Wsl,
}

impl PreflightCheck {
    /// Canonical lowercase name used in CLI flags and JSON output.
    pub fn as_str(self) -> &'static str {
        match self {
            PreflightCheck::Fmt => "fmt",
            PreflightCheck::Clippy => "clippy",
            PreflightCheck::Embed => "embed",
            PreflightCheck::Test => "test",
            PreflightCheck::Wsl => "wsl",
        }
    }

    /// Parses a single check token (`fmt | clippy | embed | test | wsl`).
    pub fn parse(raw: &str) -> Result<Self, String> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "fmt" => Ok(PreflightCheck::Fmt),
            "clippy" => Ok(PreflightCheck::Clippy),
            "embed" => Ok(PreflightCheck::Embed),
            "test" => Ok(PreflightCheck::Test),
            "wsl" => Ok(PreflightCheck::Wsl),
            other => Err(format!(
                "unknown preflight check '{other}' (expected fmt, clippy, embed, test, or wsl)"
            )),
        }
    }

    /// Returns `true` for the strictly static read-only checks permitted over MCP.
    pub fn allowed_on_mcp(self) -> bool {
        matches!(
            self,
            PreflightCheck::Fmt | PreflightCheck::Clippy | PreflightCheck::Embed
        )
    }
}

/// Parsed options for `fabrica preflight` (CLI or strictly read-only MCP).
#[derive(Debug, Clone)]
pub struct PreflightOptions {
    pub help: bool,
    pub project_root: Option<PathBuf>,
    pub workspace_dir: Option<PathBuf>,
    pub repos: Vec<String>,
    pub allow_home_root: bool,
    pub checks: Vec<PreflightCheck>,
    pub targets: Vec<String>,
    pub clean_home: bool,
    pub wsl: bool,
    pub wsl_distro: Option<String>,
    pub strict_targets: bool,
    pub no_fail_fast: bool,
    pub jobs: usize,
    pub wait_ms: u64,
    pub verbose: bool,
    pub json: bool,
}

impl Default for PreflightOptions {
    fn default() -> Self {
        Self {
            help: false,
            project_root: None,
            workspace_dir: None,
            repos: Vec::new(),
            allow_home_root: false,
            checks: vec![
                PreflightCheck::Fmt,
                PreflightCheck::Clippy,
                PreflightCheck::Embed,
                PreflightCheck::Test,
            ],
            targets: vec!["windows".into(), "macos".into(), "linux".into()],
            clean_home: true,
            wsl: false,
            wsl_distro: None,
            strict_targets: false,
            no_fail_fast: false,
            jobs: 1,
            wait_ms: DEFAULT_PREFLIGHT_CLI_WAIT_MS,
            verbose: false,
            json: false,
        }
    }
}

impl PreflightOptions {
    /// Parses CLI arguments after the `preflight` subcommand token.
    pub fn parse_cli(args: &[String]) -> Result<Self, String> {
        let mut opts = Self::default();
        let (mut custom_checks, mut custom_targets) = (false, false);
        let mut i = 0;
        while i < args.len() {
            match args[i].as_str() {
                "-h" | "--help" => opts.help = true,
                "--project-root" => {
                    i += 1;
                    opts.project_root = Some(PathBuf::from(next_arg(args, i, "--project-root")?));
                }
                "--workspace-dir" => {
                    i += 1;
                    opts.workspace_dir = Some(PathBuf::from(next_arg(args, i, "--workspace-dir")?));
                }
                "--repos" => {
                    i += 1;
                    opts.repos.extend(split_csv(next_arg(args, i, "--repos")?));
                }
                "--checks" => {
                    i += 1;
                    parse_checks_csv(
                        next_arg(args, i, "--checks")?,
                        &mut opts.checks,
                        &mut custom_checks,
                    )?;
                }
                "--targets" => {
                    i += 1;
                    parse_targets_csv(
                        next_arg(args, i, "--targets")?,
                        &mut opts.targets,
                        &mut custom_targets,
                    )?;
                }
                "--allow-home-root" => opts.allow_home_root = true,
                "--clean-home" => opts.clean_home = true,
                "--no-clean-home" => opts.clean_home = false,
                "--wsl" => opts.wsl = true,
                "--wsl-distro" => {
                    i += 1;
                    let d = next_arg(args, i, "--wsl-distro")?;
                    validate_distro_name(d)?;
                    opts.wsl_distro = Some(d.to_string());
                    opts.wsl = true;
                }
                "--strict-targets" => opts.strict_targets = true,
                "--no-fail-fast" => opts.no_fail_fast = true,
                "--jobs" => {
                    i += 1;
                    let raw = next_arg(args, i, "--jobs")?;
                    let n = raw
                        .parse::<usize>()
                        .map_err(|_| format!("invalid --jobs integer '{raw}'"))?;
                    if n == 0 {
                        return Err("--jobs must be >= 1".into());
                    }
                    opts.jobs = n.clamp(1, 4);
                }
                "--wait-ms" => {
                    i += 1;
                    let raw = next_arg(args, i, "--wait-ms")?;
                    let ms = raw
                        .parse::<u64>()
                        .map_err(|_| format!("invalid --wait-ms integer '{raw}'"))?;
                    opts.wait_ms = ms.clamp(1_000, MAX_PREFLIGHT_CLI_WAIT_MS);
                }
                "--verbose" => opts.verbose = true,
                "--json" => opts.json = true,
                other => return Err(format!("unknown flag '{other}' for preflight")),
            }
            i += 1;
        }
        finalize_options(opts)
    }

    /// JSON Schema for strictly read-only MCP `fabrica_preflight` (`additionalProperties: false`).
    pub fn mcp_schema() -> JsonValue {
        let s = |v: &str| JsonValue::Str(v.to_string());
        let prop = |ty: &str, desc: &str| {
            JsonValue::object(vec![("type", s(ty)), ("description", s(desc))])
        };
        let arr_prop = |desc: &str| {
            JsonValue::object(vec![
                ("type", s("array")),
                ("items", JsonValue::object(vec![("type", s("string"))])),
                ("description", s(desc)),
            ])
        };
        JsonValue::object(vec![
            ("type", s("object")),
            (
                "properties",
                JsonValue::object(vec![
                    ("project_root", prop("string", "Single target repo root (refuses $HOME/roots unless allow_home_root is true).")),
                    ("workspace_dir", prop("string", "Parent container directory of child Rust git repositories.")),
                    ("repos", arr_prop("Optional repo name filter (requires workspace_dir).")),
                    ("allow_home_root", prop("boolean", "Explicit override permitting $HOME or filesystem root.")),
                    ("checks", arr_prop("Static read-only checks to run: fmt, clippy, embed (default: all three; test/wsl are CLI-only).")),
                    ("targets", arr_prop("OS aliases (windows, macos, linux) or rustc triples (default: windows, macos, linux).")),
                    ("wait_ms", prop("integer", "Bounded synchronous budget in milliseconds (default 60000, max 120000).")),
                    ("verbose", prop("boolean", "When true, returns full untruncated payload (default compact <= 2 KiB).")),
                ]),
            ),
            ("additionalProperties", JsonValue::Bool(false)),
        ])
    }

    /// Parses strictly read-only MCP arguments (`additionalProperties: false`).
    pub fn parse_mcp(args: &JsonValue) -> Result<Self, String> {
        let entries = args
            .as_object()
            .ok_or_else(|| "tool arguments must be a JSON object".to_string())?;
        for (key, _) in entries {
            if !matches!(
                key.as_str(),
                "project_root"
                    | "workspace_dir"
                    | "repos"
                    | "allow_home_root"
                    | "checks"
                    | "targets"
                    | "wait_ms"
                    | "verbose"
            ) {
                return Err(format!(
                    "unknown parameter '{key}' (additionalProperties: false)"
                ));
            }
        }
        let mut opts = Self {
            checks: vec![
                PreflightCheck::Fmt,
                PreflightCheck::Clippy,
                PreflightCheck::Embed,
            ],
            wait_ms: DEFAULT_PREFLIGHT_MCP_WAIT_MS,
            json: true,
            ..Self::default()
        };
        opts.project_root = opt_str(args, "project_root")?.map(PathBuf::from);
        opts.workspace_dir = opt_str(args, "workspace_dir")?.map(PathBuf::from);
        if let Some(arr) = opt_str_array(args, "repos")? {
            opts.repos = arr;
        }
        opts.allow_home_root = opt_bool(args, "allow_home_root")?.unwrap_or(false);
        opts.verbose = opt_bool(args, "verbose")?.unwrap_or(false);
        if let Some(v) = args
            .get("wait_ms")
            .filter(|v| !matches!(v, JsonValue::Null))
        {
            let ms = v
                .as_u64()
                .ok_or_else(|| "wait_ms must be a non-negative integer".to_string())?;
            opts.wait_ms = ms.clamp(1_000, MAX_PREFLIGHT_MCP_WAIT_MS);
        }
        if let Some(raw) = opt_str_array(args, "checks")? {
            if raw.is_empty() {
                return Err("checks must not be empty".into());
            }
            opts.checks.clear();
            for tok in raw {
                let c = PreflightCheck::parse(&tok)?;
                if !c.allowed_on_mcp() {
                    return Err(format!(
                        "refusing CLI-only check '{}' on read-only fabrica_preflight",
                        c.as_str()
                    ));
                }
                if !opts.checks.contains(&c) {
                    opts.checks.push(c);
                }
            }
        }
        if let Some(raw) = opt_str_array(args, "targets")? {
            if raw.is_empty() {
                return Err("targets must not be empty".into());
            }
            opts.targets.clear();
            for tok in raw {
                validate_target_token(&tok)?;
                if !opts.targets.contains(&tok) {
                    opts.targets.push(tok);
                }
            }
        }
        finalize_options(opts)
    }
}

fn finalize_options(mut opts: PreflightOptions) -> Result<PreflightOptions, String> {
    if opts.help {
        return Ok(opts);
    }
    if opts.project_root.is_some() && opts.workspace_dir.is_some() {
        return Err("cannot specify both --project-root and --workspace-dir".into());
    }
    if !opts.repos.is_empty() && opts.workspace_dir.is_none() {
        return Err("--repos requires --workspace-dir".into());
    }
    if opts.wsl && !opts.checks.contains(&PreflightCheck::Wsl) {
        opts.checks.push(PreflightCheck::Wsl);
    }
    Ok(opts)
}

fn parse_checks_csv(
    raw: &str,
    out: &mut Vec<PreflightCheck>,
    custom: &mut bool,
) -> Result<(), String> {
    let items = split_csv(raw);
    if items.is_empty() {
        return Err("--checks requires at least one check name".into());
    }
    if !*custom {
        out.clear();
        *custom = true;
    }
    for tok in items {
        let c = PreflightCheck::parse(&tok)?;
        if !out.contains(&c) {
            out.push(c);
        }
    }
    Ok(())
}

fn parse_targets_csv(raw: &str, out: &mut Vec<String>, custom: &mut bool) -> Result<(), String> {
    let items = split_csv(raw);
    if items.is_empty() {
        return Err("--targets requires at least one OS alias or triple".into());
    }
    if !*custom {
        out.clear();
        *custom = true;
    }
    for tok in items {
        validate_target_token(&tok)?;
        if !out.contains(&tok) {
            out.push(tok);
        }
    }
    Ok(())
}

fn next_arg<'a>(args: &'a [String], idx: usize, flag: &str) -> Result<&'a str, String> {
    args.get(idx)
        .map(String::as_str)
        .ok_or_else(|| format!("missing value for {flag}"))
}

fn split_csv(raw: &str) -> Vec<String> {
    raw.split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect()
}

fn validate_target_token(tok: &str) -> Result<(), String> {
    let t = tok.trim();
    if t.is_empty()
        || t.starts_with('-')
        || !t
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
    {
        return Err(format!("invalid target token '{tok}'"));
    }
    Ok(())
}

fn validate_distro_name(name: &str) -> Result<(), String> {
    let t = name.trim();
    if t.is_empty()
        || t.starts_with('-')
        || !t
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
    {
        return Err(format!("invalid --wsl-distro name '{name}'"));
    }
    Ok(())
}

fn opt_str(args: &JsonValue, key: &str) -> Result<Option<String>, String> {
    match args.get(key) {
        None | Some(JsonValue::Null) => Ok(None),
        Some(v) => v
            .as_str()
            .map(|s| Some(s.to_string()))
            .ok_or_else(|| format!("{key} must be a string")),
    }
}

fn opt_bool(args: &JsonValue, key: &str) -> Result<Option<bool>, String> {
    match args.get(key) {
        None | Some(JsonValue::Null) => Ok(None),
        Some(v) => v
            .as_bool()
            .map(Some)
            .ok_or_else(|| format!("{key} must be a boolean")),
    }
}

fn opt_str_array(args: &JsonValue, key: &str) -> Result<Option<Vec<String>>, String> {
    let Some(v) = args.get(key).filter(|v| !matches!(v, JsonValue::Null)) else {
        return Ok(None);
    };
    let arr = v
        .as_array()
        .ok_or_else(|| format!("{key} must be an array of strings"))?;
    let mut out = Vec::with_capacity(arr.len());
    for item in arr {
        let s = item
            .as_str()
            .ok_or_else(|| format!("{key} entries must be strings"))?;
        if !s.trim().is_empty() {
            out.push(s.trim().to_string());
        }
    }
    Ok(Some(out))
}
