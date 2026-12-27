//! Strictly read-only MCP tool handler (`FabricaMcpHandler`).
//!
//! First principles: exposes ONLY `fabrica_ready`, `fabrica_probe`, and
//! `fabrica_audit` with `read_only_hint = true`. Mutating commands (`provision`
//! and `baseline --apply-missing`) are physically omitted and never registered
//! or dispatched over MCP. All outputs obey the 4 Shared Standalone Conventions:
//! per-call `project_root` with `$HOME`/root refusal, compact `<= 2 KiB` default
//! with `verbose: true`, 5-state `HealthState`, and bounded `wait_ms`.

use std::path::PathBuf;

use crate::audit::SecOpsAuditor;
use crate::catalog::ToolCatalog;
use crate::ecosystems::resolve_project_root;
use crate::preflight::PreflightRunner;
use crate::preflight_opts::PreflightOptions;
use crate::preflight_plan::PreflightPlan;
use crate::probe::{ProbeEnv, ToolchainProber, DEFAULT_WAIT_MS};
use crate::ready::ReadyProbe;
use crate::velum::compact::{
    shape_json_items, shape_json_object, CompactConfig, DEFAULT_MAX_BYTES,
};
use crate::velum::json::JsonValue;
use crate::velum::mcp::{
    ErrorClass, McpHandler, McpServerInfo, ToolAnnotations, ToolResult, ToolSpec,
};

/// Strictly read-only MCP handler serving `fabrica_ready`, `fabrica_probe`, `fabrica_audit`.
#[derive(Debug, Default)]
pub struct FabricaMcpHandler;

impl FabricaMcpHandler {
    /// Creates a new read-only `FabricaMcpHandler`.
    pub fn new() -> Self {
        Self
    }
}

fn readonly_annotations(title: &str) -> ToolAnnotations {
    ToolAnnotations {
        title: title.to_string(),
        read_only_hint: true,
        destructive_hint: false,
        idempotent_hint: true,
        open_world_hint: false,
    }
}

fn common_schema(with_wait: bool) -> JsonValue {
    let mut props = vec![
        (
            "project_root",
            JsonValue::object(vec![
                ("type", JsonValue::Str("string".to_string())),
                (
                    "description",
                    JsonValue::Str(
                        "Optional repository path (resolves nearest .git root; refuses $HOME/roots unless allow_home_root is true)."
                            .to_string(),
                    ),
                ),
            ]),
        ),
        (
            "allow_home_root",
            JsonValue::object(vec![
                ("type", JsonValue::Str("boolean".to_string())),
                (
                    "description",
                    JsonValue::Str("Explicit override to permit $HOME or filesystem root.".to_string()),
                ),
            ]),
        ),
        (
            "verbose",
            JsonValue::object(vec![
                ("type", JsonValue::Str("boolean".to_string())),
                (
                    "description",
                    JsonValue::Str("When true, returns full untruncated payload (default compact <= 2 KiB).".to_string()),
                ),
            ]),
        ),
    ];
    if with_wait {
        props.push((
            "wait_ms",
            JsonValue::object(vec![
                ("type", JsonValue::Str("integer".to_string())),
                (
                    "description",
                    JsonValue::Str(
                        "Bounded synchronous probe budget in milliseconds (default 5000)."
                            .to_string(),
                    ),
                ),
            ]),
        ));
    }
    JsonValue::object(vec![
        ("type", JsonValue::Str("object".to_string())),
        ("properties", JsonValue::object(props)),
        ("additionalProperties", JsonValue::Bool(false)),
    ])
}

struct ParsedMcpArgs {
    project_root: Option<PathBuf>,
    allow_home_root: bool,
    wait_ms: u64,
    verbose: bool,
}

fn parse_args(args: &JsonValue, allow_wait: bool) -> Result<ParsedMcpArgs, String> {
    let entries = args
        .as_object()
        .ok_or_else(|| "tool arguments must be a JSON object".to_string())?;
    for (key, _) in entries {
        let allowed = matches!(key.as_str(), "project_root" | "allow_home_root" | "verbose")
            || (allow_wait && key == "wait_ms");
        if !allowed {
            return Err(format!(
                "unknown parameter '{key}' (additionalProperties: false)"
            ));
        }
    }
    let project_root = match args.get("project_root") {
        None | Some(JsonValue::Null) => None,
        Some(v) => {
            Some(PathBuf::from(v.as_str().ok_or_else(|| {
                "project_root must be a string".to_string()
            })?))
        }
    };
    let allow_home_root = match args.get("allow_home_root") {
        None | Some(JsonValue::Null) => false,
        Some(v) => v
            .as_bool()
            .ok_or_else(|| "allow_home_root must be a boolean".to_string())?,
    };
    let verbose = match args.get("verbose") {
        None | Some(JsonValue::Null) => false,
        Some(v) => v
            .as_bool()
            .ok_or_else(|| "verbose must be a boolean".to_string())?,
    };
    let wait_ms = if allow_wait {
        match args.get("wait_ms") {
            None | Some(JsonValue::Null) => DEFAULT_WAIT_MS,
            Some(v) => v
                .as_u64()
                .ok_or_else(|| "wait_ms must be a non-negative integer".to_string())?,
        }
    } else {
        DEFAULT_WAIT_MS
    };
    Ok(ParsedMcpArgs {
        project_root,
        allow_home_root,
        wait_ms,
        verbose,
    })
}

fn compact_cfg(verbose: bool) -> CompactConfig {
    if verbose {
        CompactConfig::verbose()
    } else {
        CompactConfig::compact(DEFAULT_MAX_BYTES)
    }
}

fn classify_root_err(msg: &str) -> ErrorClass {
    let lc = msg.to_ascii_lowercase();
    if lc.contains("refusing") || lc.contains("unsafe") {
        ErrorClass::PolicyDenied
    } else {
        ErrorClass::InvalidParams
    }
}

impl McpHandler for FabricaMcpHandler {
    fn server_info(&self) -> McpServerInfo {
        McpServerInfo {
            name: "fabrica-mcp".to_string(),
            version: env!("CARGO_PKG_VERSION").to_string(),
            instructions: "Strictly read-only offline toolchain prober, SecOps/SPDX compliance auditor, and local static preflight checker. Provisioning, baseline creation, and test/WSL execution are CLI-only.".to_string(),
        }
    }

    fn tools(&self) -> Vec<ToolSpec> {
        vec![
            ToolSpec {
                name: "fabrica_ready".to_string(),
                description: "Report 5-state HealthState and embedded catalog/ecosystem readiness."
                    .to_string(),
                input_schema: common_schema(false),
                annotations: readonly_annotations("Fabrica Ready"),
            },
            ToolSpec {
                name: "fabrica_probe".to_string(),
                description: "Detect repo ecosystems, probe PATH + user-local bin dirs, detect PATH shadowing, and return 5-state tool_ledger."
                    .to_string(),
                input_schema: common_schema(true),
                annotations: readonly_annotations("Fabrica Probe"),
            },
            ToolSpec {
                name: "fabrica_audit".to_string(),
                description: "Compute live SecOps + SPDX compliance inventory (includes 1-to-1 Markdown & RFC 4180 CSV payload text when verbose: true; never writes host files)."
                    .to_string(),
                input_schema: common_schema(true),
                annotations: readonly_annotations("Fabrica Audit"),
            },
            ToolSpec {
                name: "fabrica_preflight".to_string(),
                description: "Run strictly read-only local static preflight checks (fmt --check, 3-OS cross-target clippy -D warnings, and auto-detected Velum embed verification) within bounded wait_ms."
                    .to_string(),
                input_schema: PreflightOptions::mcp_schema(),
                annotations: readonly_annotations("Fabrica Preflight"),
            },
        ]
    }

    fn call_tool(&self, name: &str, args: &JsonValue) -> ToolResult {
        if name == "fabrica_preflight" {
            return call_preflight_tool(args);
        }
        let allow_wait = match name {
            "fabrica_ready" => false,
            "fabrica_probe" | "fabrica_audit" => true,
            _ => {
                return ToolResult::err(
                    ErrorClass::PolicyDenied,
                    format!("tool '{name}' is not exposed on read-only fabrica-mcp"),
                );
            }
        };
        let parsed = match parse_args(args, allow_wait) {
            Ok(p) => p,
            Err(e) => return ToolResult::err(ErrorClass::InvalidParams, e),
        };
        let cfg = compact_cfg(parsed.verbose);

        match name {
            "fabrica_ready" => {
                match ReadyProbe::check(parsed.project_root.as_deref(), parsed.allow_home_root) {
                    Ok(report) => {
                        let shaped = shape_json_object(report.to_json(), &cfg);
                        ToolResult::ok(shaped.serialized)
                    }
                    Err(e) => ToolResult::err(classify_root_err(&e), e),
                }
            }
            "fabrica_probe" => {
                let resolved = match resolve_project_root(
                    parsed.project_root.as_deref(),
                    parsed.allow_home_root,
                    false,
                ) {
                    Ok(r) => r,
                    Err(e) => return ToolResult::err(classify_root_err(&e), e),
                };
                let catalog = match ToolCatalog::load() {
                    Ok(c) => c,
                    Err(e) => return ToolResult::err(ErrorClass::Internal, e),
                };
                let probe = match ToolchainProber::new(&catalog).probe(
                    &resolved,
                    parsed.allow_home_root,
                    &ProbeEnv::from_host(parsed.wait_ms),
                ) {
                    Ok(p) => p,
                    Err(e) => return ToolResult::err(ErrorClass::Internal, e),
                };
                let items: Vec<JsonValue> = probe.tool_ledger.iter().map(|t| t.to_json()).collect();
                let shaped = shape_json_items(probe.base_json_fields(), "tool_ledger", items, &cfg);
                ToolResult::ok(shaped.serialized)
            }
            "fabrica_audit" => {
                let resolved = match resolve_project_root(
                    parsed.project_root.as_deref(),
                    parsed.allow_home_root,
                    false,
                ) {
                    Ok(r) => r,
                    Err(e) => return ToolResult::err(classify_root_err(&e), e),
                };
                let catalog = match ToolCatalog::load() {
                    Ok(c) => c,
                    Err(e) => return ToolResult::err(ErrorClass::Internal, e),
                };
                let probe = match ToolchainProber::new(&catalog).probe(
                    &resolved,
                    parsed.allow_home_root,
                    &ProbeEnv::from_host(parsed.wait_ms),
                ) {
                    Ok(p) => p,
                    Err(e) => return ToolResult::err(ErrorClass::Internal, e),
                };
                let audit = SecOpsAuditor::build(&probe);
                let items: Vec<JsonValue> = audit.rows.iter().map(|r| r.to_json()).collect();
                let shaped =
                    shape_json_items(audit.base_json_fields(parsed.verbose), "rows", items, &cfg);
                ToolResult::ok(shaped.serialized)
            }
            _ => unreachable!(),
        }
    }
}

fn call_preflight_tool(args: &JsonValue) -> ToolResult {
    let opts = match PreflightOptions::parse_mcp(args) {
        Ok(o) => o,
        Err(e) => return ToolResult::err(classify_root_err(&e), e),
    };
    let plan = match PreflightPlan::build(&opts) {
        Ok(p) => p,
        Err(e) => return ToolResult::err(classify_root_err(&e), e),
    };
    let report = PreflightRunner::run(&plan);
    let serialized = report.to_shaped_json(
        DEFAULT_MAX_BYTES,
        opts.verbose,
        "Pass verbose: true for full output.",
    );
    ToolResult::ok(serialized)
}
