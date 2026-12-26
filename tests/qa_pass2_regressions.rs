//! Pass #2 Adversarial QA regression tests for Fabrica (`F-P2-1`..`F-P2-6`).

use std::fs;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Instant;

use fabrica::audit::{md_escape, md_inline_code, rfc4180_escape, SecOpsAuditor};
use fabrica::catalog::ToolCatalog;
use fabrica::cli::CliRunner;
use fabrica::ecosystems::resolve_project_root;
use fabrica::mcp::FabricaMcpHandler;
use fabrica::probe::{ProbeEnv, ToolchainProber};
use fabrica::provision::{
    detect_agent_session, InteractiveProvisioner, ProvisionEnv, ProvisionError, ProvisionRequest,
};
use fabrica::velum::crypto::{id_hex, sha256_hex};
use fabrica::velum::json::JsonValue;
use fabrica::velum::mcp::{handle_jsonrpc_line, Access};

const EMPTY_FILE_SHA256: &str =
    "sha256:e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(tag: &str) -> Self {
        let base = {
            let td = std::env::temp_dir();
            #[cfg(unix)]
            {
                let s = td.to_string_lossy();
                if s == "/tmp"
                    || s.starts_with("/tmp/")
                    || s == "/var/tmp"
                    || s.starts_with("/var/tmp/")
                {
                    std::env::var_os("HOME")
                        .map(|h| PathBuf::from(h).join(".cache").join("fabrica-test-tmp"))
                        .unwrap_or(td)
                } else {
                    td
                }
            }
            #[cfg(not(unix))]
            {
                td
            }
        };
        let path = base.join(format!("fabrica_p2_{tag}_{}", id_hex(8)));
        fs::create_dir_all(&path).expect("create temp dir");
        Self { path }
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn create_version_shim(dir: &Path, base: &str, line: &str) {
    #[cfg(windows)]
    {
        let p = dir.join(format!("{base}.cmd"));
        let escaped = line
            .replace('^', "^^")
            .replace('&', "^&")
            .replace('<', "^<")
            .replace('>', "^>")
            .replace('|', "^|");
        fs::write(&p, format!("@echo off\r\necho {escaped}\r\n")).expect("write cmd shim");
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let p = dir.join(base);
        let sq = line.replace('\'', "'\\''");
        fs::write(&p, format!("#!/bin/sh\nprintf '%s\\n' '{sq}'\n")).expect("write sh shim");
        let mut perms = fs::metadata(&p).unwrap().permissions();
        perms.set_mode(0o755);
        fs::set_permissions(&p, perms).unwrap();
    }
}

fn run_git(repo: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .args(args)
        .current_dir(repo)
        .output()
        .expect("run git");
    assert!(
        out.status.success(),
        "git {args:?} failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

fn stage_git_symlink(repo: &Path, link_path: &str, target: &str) {
    let mut child = Command::new("git")
        .args(["hash-object", "-w", "--stdin"])
        .current_dir(repo)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn git hash-object");
    {
        use std::io::Write;
        child
            .stdin
            .as_mut()
            .unwrap()
            .write_all(target.as_bytes())
            .unwrap();
    }
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success());
    let oid = String::from_utf8_lossy(&out.stdout).trim().to_string();
    let cacheinfo = format!("120000,{oid},{link_path}");
    run_git(repo, &["update-index", "--add", "--cacheinfo", &cacheinfo]);
}

#[test]
fn f_p2_1_csv_formula_neutralization_and_markdown_injection_safety() {
    let tmp = TempDir::new("f_p2_1");
    let repo = tmp.path.join("repo` [pwn](evil.test) #INJECTED");
    let bin_dir = tmp.path.join("shims");
    fs::create_dir_all(&repo).unwrap();
    fs::create_dir_all(&bin_dir).unwrap();

    create_version_shim(
        &bin_dir,
        "typos",
        "=SUM(1,2)+[click](https://evil.test)<img src=x onerror=alert(1)>",
    );
    create_version_shim(&bin_dir, "lychee", "+1+1");
    create_version_shim(&bin_dir, "rumdl", "-1+1");
    create_version_shim(&bin_dir, "trivy", "@SUM(1+1)");

    let catalog = ToolCatalog::load().expect("catalog");
    let resolved = resolve_project_root(Some(&repo), false, false).expect("root");
    let probe = ToolchainProber::new(&catalog)
        .probe(
            &resolved,
            false,
            &ProbeEnv {
                path_dirs: vec![bin_dir],
                user_local_dirs: Vec::new(),
                host_os: if cfg!(windows) { "windows" } else { "linux" }.to_string(),
                wait_ms: 5_000,
                probe_versions: true,
            },
        )
        .expect("probe");
    let audit = SecOpsAuditor::build(&probe);

    // CSV formula cells MUST be neutralized with leading `'` (including inside RFC 4180 quotes).
    assert!(
        audit
            .csv
            .contains("\"'=SUM(1,2)+[click](https://evil.test)<img src=x onerror=alert(1)>\""),
        "quoted = formula must be neutralized: {}",
        audit.csv
    );
    assert!(audit.csv.contains(",'+1+1,"), "csv={}", audit.csv);
    assert!(audit.csv.contains(",'-1+1,"), "csv={}", audit.csv);
    assert!(audit.csv.contains(",'@SUM(1+1),"), "csv={}", audit.csv);
    assert_eq!(rfc4180_escape("\t=CMD"), "'\t=CMD");
    assert_eq!(rfc4180_escape("\r=CMD"), "\"'\r=CMD\"");

    // Markdown `project_root` must use safe multi-backtick fence and cells must escape HTML/MD.
    let root_line = audit
        .markdown
        .lines()
        .find(|l| l.starts_with("- **Project Root:** "))
        .expect("project root line");
    assert!(
        root_line.contains("``") && root_line.ends_with("``"),
        "project_root must use multi-backtick fencing: {root_line}"
    );
    assert!(!audit.markdown.contains("<img"), "raw HTML leaked into MD");
    assert!(
        audit
            .markdown
            .contains("\\[click\\](https://evil.test)&lt;img src=x onerror=alert(1)&gt;"),
        "expected escaped markdown/HTML cell: {}",
        audit.markdown
    );
    assert_eq!(
        md_escape("a\\b|c`d[e]f<g>"),
        "a\\\\b\\|c\\`d\\[e\\]f&lt;g&gt;"
    );
    assert_eq!(md_inline_code("x``y"), "```x``y```");
}

#[test]
fn f_p2_2_propagates_symlink_accounting_and_fails_closed_on_corrupt_git_index() {
    let tmp = TempDir::new("f_p2_2");
    let repo = tmp.path.join("repo");
    fs::create_dir_all(&repo).unwrap();
    run_git(&repo, &["init", "-q"]);
    fs::write(repo.join("notes.txt"), "hello\n").unwrap();
    // Stage an in-repo 120000 symlink and an escaping 120000 symlink (plus stub file on Windows).
    fs::write(repo.join("package.json"), "notes.txt").unwrap();
    stage_git_symlink(&repo, "package.json", "notes.txt");
    stage_git_symlink(&repo, "Cargo.toml", "../../outside-secret.txt");

    for sub in ["probe", "ready", "audit"] {
        let mut args = vec![
            sub.to_string(),
            "--project-root".to_string(),
            repo.to_str().unwrap().to_string(),
            "--json".to_string(),
            "--verbose".to_string(),
        ];
        if sub != "ready" {
            args.extend(["--wait-ms".to_string(), "500".to_string()]);
        }
        let mut out = Vec::new();
        let mut err = Vec::new();
        let code = CliRunner::run_with_io(&args, &mut out, &mut err);
        assert_eq!(code, 0, "{sub} stderr={}", String::from_utf8_lossy(&err));
        let val = JsonValue::parse(std::str::from_utf8(&out).unwrap().trim()).expect("json");
        let ecos = val
            .get("ecosystems")
            .and_then(JsonValue::as_array)
            .expect("ecosystems array");
        assert!(
            ecos.is_empty(),
            "{sub} must not classify 120000 symlinks as manifests: {ecos:?}"
        );
        let skipped_count = val
            .get("skipped_file_count")
            .and_then(JsonValue::as_u64)
            .expect("skipped_file_count");
        assert!(
            skipped_count >= 2,
            "{sub} expected skipped_file_count >= 2, got {val:?}"
        );
        let skipped_entries = val
            .get("skipped_entries")
            .and_then(JsonValue::as_array)
            .expect("skipped_entries");
        assert!(
            skipped_entries
                .iter()
                .filter_map(JsonValue::as_str)
                .any(|s| s.starts_with("package.json")),
            "{sub} missing package.json in skipped_entries: {skipped_entries:?}"
        );
        let escapes = val
            .get("symlink_escapes")
            .and_then(JsonValue::as_array)
            .expect("symlink_escapes");
        assert!(
            escapes
                .iter()
                .filter_map(JsonValue::as_str)
                .any(|s| s == "Cargo.toml"),
            "{sub} missing Cargo.toml in symlink_escapes: {escapes:?}"
        );
    }

    // Corrupt `.git/index` MUST fail closed (exit 1) across ready/probe/audit.
    fs::write(repo.join(".git").join("index"), b"CORRUPT_INDEX_BYTES").unwrap();
    for sub in ["ready", "probe", "audit"] {
        let mut args = vec![
            sub.to_string(),
            "--project-root".to_string(),
            repo.to_str().unwrap().to_string(),
            "--json".to_string(),
        ];
        if sub != "ready" {
            args.extend(["--wait-ms".to_string(), "500".to_string()]);
        }
        let mut out = Vec::new();
        let mut err = Vec::new();
        let code = CliRunner::run_with_io(&args, &mut out, &mut err);
        assert_eq!(
            code,
            1,
            "{sub} must fail closed on corrupt .git/index, stdout={}",
            String::from_utf8_lossy(&out)
        );
    }
}

#[test]
fn f_p2_3_provision_refuses_legatus_and_harness_subagent_env_vars() {
    let catalog = ToolCatalog::load().expect("catalog");
    let prov = InteractiveProvisioner::new(&catalog);

    for (k, v) in [
        ("LEGATUS_SUBAGENT", "1"),
        ("legatus_subagent", "true"),
        ("MEM_HARNESS_SUBAGENT", "1"),
        ("HARNESS_SUBAGENT", "yes"),
        ("SWARM_WORKER", "worker-1"),
        ("LEGATUS_RUN_ID", "leg-run-42"),
        ("MEM_HARNESS", "yes"),
    ] {
        assert!(
            detect_agent_session(&[(k.to_string(), v.to_string())]).is_some(),
            "{k}={v} must trigger detect_agent_session"
        );
        let mut r = Cursor::new(b"y\n".to_vec());
        let mut w = Vec::new();
        let res = prov.run(
            &ProvisionRequest {
                project_root: None,
                allow_home_root: false,
                categories: vec!["core-secops".to_string()],
            },
            &ProvisionEnv {
                is_stdin_tty: true,
                is_stdout_tty: true,
                env_vars: vec![(k.to_string(), v.to_string())],
                host_os: "windows".to_string(),
                dry_run: true,
                available_managers: None,
            },
            &mut r,
            &mut w,
        );
        assert!(
            matches!(res, Err(ProvisionError::AgentSessionRefused(_))),
            "{k}={v} must return AgentSessionRefused, got {res:?}"
        );
    }

    for (k, v) in [
        ("MEM_HARNESS", "0"),
        ("MEM_HARNESS", "false"),
        ("LEGATUS_SUBAGENT", "0"),
        ("LEGATUS_SUBAGENT", "FALSE"),
    ] {
        assert!(
            detect_agent_session(&[(k.to_string(), v.to_string())]).is_none(),
            "{k}={v} should not trigger detect_agent_session"
        );
    }

    // Live CLI binary must refuse on agent-session BEFORE TTY check.
    let bin = env!("CARGO_BIN_EXE_fabrica");
    let out = Command::new(bin)
        .args(["provision", "--dry-run"])
        .env_remove("CLAUDECODE")
        .env("LEGATUS_SUBAGENT", "1")
        .output()
        .expect("spawn fabrica provision");
    assert_eq!(out.status.code(), Some(1));
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("agent session"),
        "stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn f_p2_4_concurrent_multi_process_baseline_apply_missing_has_zero_torn_reads() {
    let bin = env!("CARGO_BIN_EXE_fabrica");
    for round in 0..3 {
        let tmp = TempDir::new(&format!("f_p2_4_r{round}"));
        let repo = tmp.path.join("repo");
        fs::create_dir_all(&repo).unwrap();
        fs::write(repo.join("CMakeLists.txt"), "project(race)\n").unwrap();
        fs::write(repo.join("Cargo.toml"), "[package]\nname=\"race\"\n").unwrap();

        let mut children = Vec::new();
        for _ in 0..4 {
            children.push(
                Command::new(bin)
                    .args([
                        "baseline",
                        "--apply-missing",
                        "--json",
                        "--verbose",
                        "--project-root",
                        repo.to_str().unwrap(),
                    ])
                    .stdout(Stdio::piped())
                    .stderr(Stdio::piped())
                    .spawn()
                    .expect("spawn fabrica baseline"),
            );
        }

        let mut parsed_reports = Vec::new();
        for child in children {
            let out = child.wait_with_output().expect("wait baseline");
            assert!(
                out.status.success(),
                "round {round} failed: stderr={}",
                String::from_utf8_lossy(&out.stderr)
            );
            let val = JsonValue::parse(std::str::from_utf8(&out.stdout).unwrap().trim())
                .expect("valid json");
            parsed_reports.push(val);
        }

        for rep in &parsed_reports {
            let files = rep.get("files").and_then(JsonValue::as_array).unwrap();
            for rec in files {
                let rel = rec.get("path").and_then(JsonValue::as_str).unwrap();
                let sha = rec.get("sha256").and_then(JsonValue::as_str).unwrap();
                assert_ne!(
                    sha, EMPTY_FILE_SHA256,
                    "round {round} torn 0-byte read detected on '{rel}'"
                );
                let disk_sha = format!("sha256:{}", sha256_hex(&fs::read(repo.join(rel)).unwrap()));
                assert_eq!(sha, disk_sha, "round {round} digest mismatch on '{rel}'");
            }
        }

        // Verify zero temp files leaked anywhere inside repo.
        let mut stack = vec![repo.clone()];
        while let Some(dir) = stack.pop() {
            for ent in fs::read_dir(dir).unwrap().flatten() {
                let p = ent.path();
                if p.is_dir() {
                    stack.push(p);
                } else {
                    let name = ent.file_name().to_string_lossy().into_owned();
                    assert!(!name.contains(".fabrica-tmp-"), "leaked temp file '{name}'");
                }
            }
        }
    }
}

#[test]
fn f_p2_5_fabrica_mcp_rejects_unknown_cli_args_without_hanging() {
    let bin = env!("CARGO_BIN_EXE_fabrica-mcp");
    for bad_arg in ["--bogus", "bogus-subcmd"] {
        let start = Instant::now();
        let child = Command::new(bin)
            .arg(bad_arg)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn fabrica-mcp");
        let out = child.wait_with_output().expect("wait fabrica-mcp");
        assert!(
            start.elapsed().as_secs() < 5,
            "fabrica-mcp {bad_arg} hung on stdin"
        );
        assert_eq!(
            out.status.code(),
            Some(2),
            "fabrica-mcp {bad_arg} must exit 2, stderr={}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
}

#[test]
fn f_p2_6_fabrica_mcp_enforces_additional_properties_false() {
    let tmp = TempDir::new("f_p2_6");
    let repo = tmp.path.join("repo");
    fs::create_dir_all(&repo).unwrap();
    let handler = FabricaMcpHandler::new();

    for (tool, extra_key, extra_val) in [
        (
            "fabrica_ready",
            "hallucinated_extra_param",
            JsonValue::Str("evil".into()),
        ),
        ("fabrica_ready", "wait_ms", JsonValue::Int(500)),
        ("fabrica_probe", "unknown_flag", JsonValue::Bool(true)),
        ("fabrica_audit", "evil_key", JsonValue::Int(1)),
    ] {
        let req = JsonValue::object(vec![
            ("jsonrpc", JsonValue::Str("2.0".into())),
            ("id", JsonValue::Int(1)),
            ("method", JsonValue::Str("tools/call".into())),
            (
                "params",
                JsonValue::object(vec![
                    ("name", JsonValue::Str(tool.into())),
                    (
                        "arguments",
                        JsonValue::object(vec![
                            (
                                "project_root",
                                JsonValue::Str(repo.to_str().unwrap().into()),
                            ),
                            (extra_key, extra_val),
                        ]),
                    ),
                ]),
            ),
        ])
        .to_json_string();
        let resp = handle_jsonrpc_line(&handler, Access::ReadOnly, &req).expect("response");
        let parsed = JsonValue::parse(&resp).expect("json");
        assert_eq!(
            parsed
                .get("result")
                .and_then(|r| r.get("isError"))
                .and_then(JsonValue::as_bool),
            Some(true),
            "{tool} with '{extra_key}' must fail with isError=true: {resp}"
        );
        assert!(
            resp.contains("invalid_params") && resp.contains("additionalProperties"),
            "{tool} with '{extra_key}' must return InvalidParams: {resp}"
        );
    }
}
