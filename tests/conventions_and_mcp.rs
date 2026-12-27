use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};

use fabrica::cli::CliRunner;
use fabrica::mcp::FabricaMcpHandler;
use fabrica::velum::compact::DEFAULT_MAX_BYTES;
use fabrica::velum::crypto::id_hex;
use fabrica::velum::health::{HealthState, ReadyEnvelope};
use fabrica::velum::json::JsonValue;
use fabrica::velum::mcp::{handle_jsonrpc_line, Access};

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(prefix: &str) -> Self {
        let path = std::env::temp_dir().join(format!("fabrica_mcp_{prefix}_{}", id_hex(8)));
        fs::create_dir_all(&path).expect("create temp dir");
        Self { path }
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

#[test]
fn refuses_home_and_filesystem_roots_across_cli_and_mcp() {
    let handler = FabricaMcpHandler::new();

    let mut forbidden_list: Vec<String> = vec![
        r"C:\Users\alice".to_string(),
        "/Users/bob".to_string(),
        "/home/carol".to_string(),
        "/".to_string(),
        r"C:\".to_string(),
    ];
    if let Ok(h) = std::env::var("USERPROFILE").or_else(|_| std::env::var("HOME")) {
        if !h.trim().is_empty() {
            forbidden_list.push(h);
        }
    }

    for forbidden in &forbidden_list {
        let mut out = Vec::new();
        let mut err = Vec::new();
        let code = CliRunner::run_with_io(
            &[
                "ready".to_string(),
                "--json".to_string(),
                "--project-root".to_string(),
                forbidden.to_string(),
            ],
            &mut out,
            &mut err,
        );
        assert_eq!(code, 1, "CLI must refuse forbidden root '{forbidden}'");

        let req = JsonValue::object(vec![
            ("jsonrpc", JsonValue::Str("2.0".to_string())),
            ("id", JsonValue::Int(1)),
            ("method", JsonValue::Str("tools/call".to_string())),
            (
                "params",
                JsonValue::object(vec![
                    ("name", JsonValue::Str("fabrica_ready".to_string())),
                    (
                        "arguments",
                        JsonValue::object(vec![(
                            "project_root",
                            JsonValue::Str(forbidden.to_string()),
                        )]),
                    ),
                ]),
            ),
        ])
        .to_json_string();
        let resp = handle_jsonrpc_line(&handler, Access::ReadOnly, &req).expect("response");
        let parsed = JsonValue::parse(&resp).expect("valid json");
        assert_eq!(
            parsed
                .get("result")
                .and_then(|r| r.get("isError"))
                .and_then(JsonValue::as_bool),
            Some(true),
            "MCP must refuse forbidden root '{forbidden}': {resp}"
        );
        assert!(resp.contains("policy_denied"), "resp={resp}");
    }
}

#[test]
fn ready_emits_distinct_five_state_health_and_nested_subdir_resolves_git_root() {
    let tmp = TempDir::new("ready");
    let empty_repo = tmp.path.join("empty_repo");
    fs::create_dir_all(&empty_repo).unwrap();

    // Empty dir -> READY_EMPTY (distinct from ToolLedgerState).
    let mut out1 = Vec::new();
    let mut err1 = Vec::new();
    let code1 = CliRunner::run_with_io(
        &[
            "ready".to_string(),
            "--json".to_string(),
            "--project-root".to_string(),
            empty_repo.to_str().unwrap().to_string(),
        ],
        &mut out1,
        &mut err1,
    );
    assert_eq!(code1, 0, "stderr={}", String::from_utf8_lossy(&err1));
    let val1 = JsonValue::parse(std::str::from_utf8(&out1).unwrap().trim()).unwrap();
    let env1 = ReadyEnvelope::from_json(&val1).expect("parse ReadyEnvelope");
    assert_eq!(env1.health, HealthState::ReadyEmpty);
    assert!(env1.ready);

    // Git repo with Cargo.toml queried from nested subdir -> resolves root & READY.
    let rust_repo = tmp.path.join("rust_repo");
    let nested = rust_repo.join("src").join("nested");
    fs::create_dir_all(&nested).unwrap();
    let st = Command::new("git")
        .args(["init", "-q"])
        .current_dir(&rust_repo)
        .status()
        .unwrap();
    assert!(st.success());
    fs::write(rust_repo.join("Cargo.toml"), "[package]\nname=\"demo\"\n").unwrap();

    let mut out2 = Vec::new();
    let mut err2 = Vec::new();
    let code2 = CliRunner::run_with_io(
        &[
            "ready".to_string(),
            "--json".to_string(),
            "--project-root".to_string(),
            nested.to_str().unwrap().to_string(),
        ],
        &mut out2,
        &mut err2,
    );
    assert_eq!(code2, 0);
    let val2 = JsonValue::parse(std::str::from_utf8(&out2).unwrap().trim()).unwrap();
    let env2 = ReadyEnvelope::from_json(&val2).expect("parse ReadyEnvelope");
    assert_eq!(env2.health, HealthState::Ready);
    assert!(val2
        .get("project_root")
        .and_then(JsonValue::as_str)
        .unwrap()
        .ends_with("rust_repo"));
}

#[test]
fn compact_default_stays_within_budget_and_mcp_is_strictly_readonly() {
    let tmp = TempDir::new("compact");
    let repo = tmp.path.join("repo");
    fs::create_dir_all(&repo).unwrap();
    fs::write(repo.join("Cargo.toml"), "[package]\nname=\"demo\"\n").unwrap();

    let handler = FabricaMcpHandler::new();

    // 1. tools/list exposes ONLY the 4 read-only tools — never provision or baseline.
    let list_resp = handle_jsonrpc_line(
        &handler,
        Access::ReadOnly,
        r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#,
    )
    .expect("tools/list");
    let list_val = JsonValue::parse(&list_resp).unwrap();
    let tools = list_val
        .get("result")
        .and_then(|r| r.get("tools"))
        .and_then(JsonValue::as_array)
        .unwrap();
    let names: Vec<&str> = tools
        .iter()
        .filter_map(|t| t.get("name").and_then(JsonValue::as_str))
        .collect();
    assert_eq!(
        names,
        vec![
            "fabrica_ready",
            "fabrica_probe",
            "fabrica_audit",
            "fabrica_preflight"
        ]
    );

    // 2. Calling forbidden mutating tools over MCP fails closed.
    for forbidden_tool in [
        "provision",
        "fabrica_provision",
        "baseline",
        "fabrica_baseline",
    ] {
        let call = format!(
            r#"{{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{{"name":"{forbidden_tool}","arguments":{{}}}}}}"#
        );
        let resp = handle_jsonrpc_line(&handler, Access::ReadOnly, &call).unwrap();
        assert!(
            resp.contains("-32004") || resp.contains("-32003"),
            "mutating tool '{forbidden_tool}' must fail closed: {resp}"
        );
    }

    // 3. Compact `fabrica_audit` stays strictly <= 2048 bytes with truncated_count & verbose_hint.
    let compact_call = JsonValue::object(vec![
        ("jsonrpc", JsonValue::Str("2.0".to_string())),
        ("id", JsonValue::Int(3)),
        ("method", JsonValue::Str("tools/call".to_string())),
        (
            "params",
            JsonValue::object(vec![
                ("name", JsonValue::Str("fabrica_audit".to_string())),
                (
                    "arguments",
                    JsonValue::object(vec![
                        (
                            "project_root",
                            JsonValue::Str(repo.to_str().unwrap().to_string()),
                        ),
                        ("wait_ms", JsonValue::Int(1000)),
                    ]),
                ),
            ]),
        ),
    ])
    .to_json_string();
    let compact_resp = handle_jsonrpc_line(&handler, Access::ReadOnly, &compact_call).unwrap();
    let compact_outer = JsonValue::parse(&compact_resp).unwrap();
    let payload_text = compact_outer
        .get("result")
        .and_then(|r| r.get("content"))
        .and_then(JsonValue::as_array)
        .and_then(|a| a.first())
        .and_then(|c| c.get("text"))
        .and_then(JsonValue::as_str)
        .unwrap();
    assert!(
        payload_text.len() <= DEFAULT_MAX_BYTES,
        "compact MCP payload exceeded {} bytes: {}",
        DEFAULT_MAX_BYTES,
        payload_text.len()
    );
    let payload_json = JsonValue::parse(payload_text).unwrap();
    assert!(
        payload_json
            .get("truncated_count")
            .and_then(JsonValue::as_u64)
            .unwrap_or(0)
            > 0,
        "compact audit must report truncated_count > 0"
    );
    assert!(payload_json.get("verbose_hint").is_some());

    // 4. Verbose `fabrica_audit` returns full markdown + csv in-memory without writing repo files.
    let verbose_call = JsonValue::object(vec![
        ("jsonrpc", JsonValue::Str("2.0".to_string())),
        ("id", JsonValue::Int(4)),
        ("method", JsonValue::Str("tools/call".to_string())),
        (
            "params",
            JsonValue::object(vec![
                ("name", JsonValue::Str("fabrica_audit".to_string())),
                (
                    "arguments",
                    JsonValue::object(vec![
                        (
                            "project_root",
                            JsonValue::Str(repo.to_str().unwrap().to_string()),
                        ),
                        ("wait_ms", JsonValue::Int(1000)),
                        ("verbose", JsonValue::Bool(true)),
                    ]),
                ),
            ]),
        ),
    ])
    .to_json_string();
    let verbose_resp = handle_jsonrpc_line(&handler, Access::ReadOnly, &verbose_call).unwrap();
    assert!(verbose_resp.contains("Out-of-Process CLI Copyleft"));
    let entries: Vec<_> = fs::read_dir(&repo).unwrap().flatten().collect();
    assert_eq!(entries.len(), 1, "MCP audit must NEVER write files to repo");

    // 5. Live stdio smoke test against the compiled `fabrica-mcp` binary.
    let mcp_bin = env!("CARGO_BIN_EXE_fabrica-mcp");
    let mut child = Command::new(mcp_bin)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn fabrica-mcp");
    {
        let stdin = child.stdin.as_mut().unwrap();
        writeln!(
            stdin,
            r#"{{"jsonrpc":"2.0","id":1,"method":"initialize","params":{{"protocolVersion":"2025-11-25","capabilities":{{}},"clientInfo":{{"name":"test","version":"1"}}}}}}"#
        )
        .unwrap();
        writeln!(stdin, r#"{{"jsonrpc":"2.0","id":2,"method":"tools/list"}}"#).unwrap();
    }
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    let lines: Vec<&str> = stdout.lines().filter(|l| !l.trim().is_empty()).collect();
    assert_eq!(lines.len(), 2, "expected initialize + tools/list responses");
    assert!(lines[0].contains("fabrica-mcp"));
    let list_json = JsonValue::parse(lines[1]).expect("parse live tools/list JSON");
    let live_names: Vec<&str> = list_json
        .get("result")
        .and_then(|r| r.get("tools"))
        .and_then(JsonValue::as_array)
        .unwrap()
        .iter()
        .filter_map(|t| t.get("name").and_then(JsonValue::as_str))
        .collect();
    assert_eq!(
        live_names,
        vec![
            "fabrica_ready",
            "fabrica_probe",
            "fabrica_audit",
            "fabrica_preflight"
        ]
    );

    // 6. F2 UX: `fabrica-mcp --help` and `--version` exit 0 immediately without blocking on stdin.
    for flag in ["--help", "--version"] {
        let out = Command::new(mcp_bin)
            .arg(flag)
            .stdin(Stdio::null())
            .output()
            .expect("run fabrica-mcp flag");
        assert!(out.status.success(), "fabrica-mcp {flag} must exit 0");
        assert!(
            String::from_utf8_lossy(&out.stdout).contains("fabrica-mcp"),
            "stdout={}",
            String::from_utf8_lossy(&out.stdout)
        );
    }
}
