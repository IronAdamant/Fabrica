use std::fs;
use std::io::Cursor;
use std::path::PathBuf;
use std::process::Command;

use fabrica::audit::{SecOpsAuditor, AUDIT_COLUMNS};
use fabrica::catalog::ToolCatalog;
use fabrica::cli::CliRunner;
use fabrica::ecosystems::resolve_project_root;
use fabrica::probe::{ProbeEnv, ToolchainProber};
use fabrica::provision::{
    detect_agent_session, InteractiveProvisioner, ProvisionEnv, ProvisionError, ProvisionRequest,
};
use fabrica::velum::crypto::id_hex;

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(prefix: &str) -> Self {
        let path = std::env::temp_dir().join(format!("fabrica_aud_{prefix}_{}", id_hex(8)));
        fs::create_dir_all(&path).expect("create temp dir");
        Self { path }
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

/// Strict RFC 4180 CSV parser verifying valid quoting, doubled quotes, and CRLF boundaries.
fn parse_rfc4180_csv(input: &str) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut field = String::new();
    let bytes = input.as_bytes();
    let mut i = 0;
    let mut in_quotes = false;
    let mut at_field_start = true;

    while i < bytes.len() {
        let b = bytes[i];
        if in_quotes {
            if b == b'"' {
                if bytes.get(i + 1) == Some(&b'"') {
                    field.push('"');
                    i += 2;
                    continue;
                }
                in_quotes = false;
                i += 1;
                continue;
            }
            field.push(b as char);
            i += 1;
        } else {
            match b {
                b'"' if at_field_start => {
                    in_quotes = true;
                    at_field_start = false;
                    i += 1;
                }
                b',' => {
                    row.push(std::mem::take(&mut field));
                    at_field_start = true;
                    i += 1;
                }
                b'\r' if bytes.get(i + 1) == Some(&b'\n') => {
                    row.push(std::mem::take(&mut field));
                    rows.push(std::mem::take(&mut row));
                    at_field_start = true;
                    i += 2;
                }
                b'\n' => {
                    row.push(std::mem::take(&mut field));
                    rows.push(std::mem::take(&mut row));
                    at_field_start = true;
                    i += 1;
                }
                _ => {
                    field.push(b as char);
                    at_field_start = false;
                    i += 1;
                }
            }
        }
    }
    assert!(!in_quotes, "unterminated RFC 4180 quote in CSV");
    if !field.is_empty() || !row.is_empty() {
        row.push(field);
        rows.push(row);
    }
    rows
}

fn parse_markdown_table_rows(md: &str) -> Vec<Vec<String>> {
    let mut table_rows = Vec::new();
    for line in md.lines() {
        if !line.starts_with("| ") || !line.ends_with(" |") {
            continue;
        }
        if line.contains(":---") {
            continue;
        }
        let inner = &line[2..line.len() - 2];
        // Split unescaped ` | ` separators and unescape `\|` -> `|`.
        let cells: Vec<String> = inner.split(" | ").map(|c| c.replace("\\|", "|")).collect();
        table_rows.push(cells);
    }
    table_rows
}

#[test]
fn audit_emits_valid_rfc4180_csv_with_exact_one_to_one_markdown_parity() {
    let tmp = TempDir::new("parity");
    let repo = tmp.path.join("repo");
    fs::create_dir_all(&repo).unwrap();
    fs::write(repo.join("Cargo.toml"), "[package]\nname=\"demo\"\n").unwrap();
    fs::write(repo.join("go.mod"), "module example.com/demo\n").unwrap();

    let catalog = ToolCatalog::load().expect("catalog");
    let resolved = resolve_project_root(Some(&repo), false, false).expect("root");
    let probe = ToolchainProber::new(&catalog)
        .probe(
            &resolved,
            false,
            &ProbeEnv {
                path_dirs: Vec::new(),
                user_local_dirs: Vec::new(),
                host_os: "windows".to_string(),
                wait_ms: 2_000,
                probe_versions: false,
            },
        )
        .expect("probe");
    let audit = SecOpsAuditor::build(&probe);

    let csv_rows = parse_rfc4180_csv(&audit.csv);
    let md_rows = parse_markdown_table_rows(&audit.markdown);

    assert_eq!(
        csv_rows.len(),
        md_rows.len(),
        "CSV and Markdown table must have identical row counts"
    );
    assert_eq!(csv_rows.len(), catalog.tools().len() + 1);
    let expected_header: Vec<String> = AUDIT_COLUMNS.iter().map(|s| s.to_string()).collect();
    assert_eq!(csv_rows[0], expected_header);
    assert_eq!(md_rows[0], expected_header);

    for (idx, (csv_row, md_row)) in csv_rows.iter().zip(md_rows.iter()).enumerate() {
        assert_eq!(csv_row.len(), 9, "row {idx} CSV must have 9 columns");
        assert_eq!(md_row.len(), 9, "row {idx} Markdown must have 9 columns");
        for (col, (csv_cell, md_cell)) in csv_row.iter().zip(md_row.iter()).enumerate() {
            let neutralized = matches!(
                md_cell.as_bytes().first(),
                Some(b'=' | b'+' | b'-' | b'@' | b'\t' | b'\r')
            );
            let expected_csv = if neutralized {
                format!("'{md_cell}")
            } else {
                md_cell.clone()
            };
            assert_eq!(
                csv_cell, &expected_csv,
                "row {idx} col {col} mismatch between OWASP-neutralized RFC 4180 CSV and Markdown"
            );
        }
    }

    // Verify mandatory offline/no-telemetry flags and copyleft CLI posture exist.
    assert!(audit
        .markdown
        .contains("--offline-scan --skip-db-update --disable-telemetry"));
    assert!(audit.markdown.contains("--metrics=off"));
    assert!(audit.markdown.contains("--offline"));
    assert!(audit.markdown.contains("--modules-download-mode=readonly"));
    assert!(audit
        .markdown
        .contains("Out-of-Process CLI Copyleft Non-Propagation Posture"));
    assert!(audit.markdown.contains("GPL-3.0-only"));
    assert!(audit.markdown.contains("LGPL-2.1-only"));

    // Safe output writing + path escape rejection.
    let md_written = SecOpsAuditor::write_report_file(
        &resolved.root,
        PathBuf::from("reports/audit.md").as_path(),
        &audit.markdown,
    )
    .expect("write md");
    let csv_written = SecOpsAuditor::write_report_file(
        &resolved.root,
        PathBuf::from("reports/audit.csv").as_path(),
        &audit.csv,
    )
    .expect("write csv");
    assert!(md_written.is_file());
    assert!(csv_written.is_file());

    let escape_err = SecOpsAuditor::write_report_file(
        &resolved.root,
        PathBuf::from("../escape.md").as_path(),
        "bad",
    )
    .unwrap_err();
    assert!(escape_err.contains("traversal"));

    // Absolute path outside project_root MUST be refused (API + CLI exit 1).
    let outside_abs = tmp.path.join("outside_report.md");
    let abs_err =
        SecOpsAuditor::write_report_file(&resolved.root, &outside_abs, "bad").unwrap_err();
    assert!(
        abs_err.contains("outside project root") || abs_err.contains("escaping"),
        "expected outside-root refusal, got: {abs_err}"
    );
    assert!(!outside_abs.exists());

    let mut cli_out = Vec::new();
    let mut cli_err = Vec::new();
    let cli_code = CliRunner::run_with_io(
        &[
            "audit".to_string(),
            "--project-root".to_string(),
            repo.to_str().unwrap().to_string(),
            "--out-md".to_string(),
            outside_abs.to_str().unwrap().to_string(),
            "--wait-ms".to_string(),
            "500".to_string(),
        ],
        &mut cli_out,
        &mut cli_err,
    );
    assert_eq!(
        cli_code, 1,
        "CLI audit must exit 1 on outside-root --out-md"
    );
    assert!(!outside_abs.exists());

    // Absolute path strictly INSIDE project_root is accepted cleanly.
    let inside_abs = resolved.root.join("reports").join("inside_abs.md");
    let inside_written =
        SecOpsAuditor::write_report_file(&resolved.root, &inside_abs, &audit.markdown)
            .expect("write inside abs");
    assert!(inside_written.is_file());
}

#[test]
fn f1_audit_refuses_clobbering_git_internals() {
    let tmp = TempDir::new("f1_git_guard");
    let repo = tmp.path.join("repo");
    fs::create_dir_all(&repo).unwrap();
    let st = Command::new("git")
        .args(["init", "-q"])
        .current_dir(&repo)
        .status()
        .expect("git init");
    assert!(st.success());

    let git_config = repo.join(".git").join("config");
    let git_head = repo.join(".git").join("HEAD");
    let config_before = fs::read(&git_config).expect("read .git/config");
    let head_before = fs::read(&git_head).expect("read .git/HEAD");

    for bad_rel in [
        ".git/config",
        ".git/HEAD",
        ".GIT/hooks/pre-commit",
        ".git",
        "sub/.git/config",
        ".git./config",
        ".git /config",
        ".git. ./HEAD",
        "sub/.git./config",
    ] {
        let err = SecOpsAuditor::write_report_file(&repo, PathBuf::from(bad_rel).as_path(), "pwn")
            .unwrap_err();
        assert!(
            err.contains(".git"),
            "expected .git refusal for '{bad_rel}', got: {err}"
        );
    }

    // Absolute path targeting <repo>/.git/config must also be refused.
    let abs_err = SecOpsAuditor::write_report_file(&repo, &git_config, "pwn").unwrap_err();
    assert!(abs_err.contains(".git"), "got: {abs_err}");

    // CLI `--out-md` and `--out-csv` (including NTFS trailing dot/space aliases) MUST exit 1.
    for (flag, target) in [
        ("--out-md", ".git/config"),
        ("--out-csv", ".git/HEAD"),
        ("--out-md", ".git./config"),
        ("--out-csv", ".git /HEAD"),
    ] {
        let mut out = Vec::new();
        let mut err = Vec::new();
        let code = CliRunner::run_with_io(
            &[
                "audit".to_string(),
                "--project-root".to_string(),
                repo.to_str().unwrap().to_string(),
                flag.to_string(),
                target.to_string(),
                "--wait-ms".to_string(),
                "500".to_string(),
            ],
            &mut out,
            &mut err,
        );
        assert_eq!(code, 1, "CLI audit {flag} {target} must exit 1");
        assert!(
            String::from_utf8_lossy(&err).contains(".git"),
            "stderr={}",
            String::from_utf8_lossy(&err)
        );
    }

    assert_eq!(fs::read(&git_config).unwrap(), config_before);
    assert_eq!(fs::read(&git_head).unwrap(), head_before);
    assert!(!repo.join(".git").join("hooks").join("pre-commit").exists());
}

#[test]
fn catalog_enforces_zero_pipe_to_shell_and_channel_hardening() {
    let catalog = ToolCatalog::load().expect("embedded catalog must pass validation");
    assert!(catalog.tools().len() >= 20);

    for bad_cmd in [
        vec!["curl", "-fsSL", "https://x.test/i.sh", "|", "sh"],
        vec!["wget", "-qO-", "https://x.test/i.sh", "|", "bash"],
        vec!["irm", "https://x.test/i.ps1", "|", "iex"],
        vec!["npm", "install", "-g", "foo"],
        vec!["cargo", "install", "ast-grep"],
        vec!["winget", "install", "Trivy"],
        vec!["brew", "install", "trivy; rm -rf /"],
    ] {
        let argv: Vec<String> = bad_cmd.into_iter().map(str::to_string).collect();
        assert!(
            ToolCatalog::validate_command_tokens(&argv).is_err(),
            "forbidden command {argv:?} must be rejected"
        );
    }
}

#[test]
fn provision_refuses_agent_env_non_tty_and_dirty_worktree_and_honors_dry_run() {
    let catalog = ToolCatalog::load().expect("catalog");
    let prov = InteractiveProvisioner::new(&catalog);

    // 1. Every agent-session environment variable must trigger immediate refusal.
    for (k, v) in [
        ("CLAUDECODE", "1"),
        ("CLAUDE_CODE_ENTRYPOINT", "cli"),
        ("ANTIGRAVITY_AGENT", "true"),
        ("MEM_HARNESS", "1"),
    ] {
        let detected = detect_agent_session(&[(k.to_string(), v.to_string())]);
        assert!(detected.is_some(), "{k}={v} must be refused");

        let mut reader = Cursor::new(b"y\n".to_vec());
        let mut writer = Vec::new();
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
            &mut reader,
            &mut writer,
        );
        assert!(
            matches!(res, Err(ProvisionError::AgentSessionRefused(_))),
            "{k}={v} must return AgentSessionRefused, got {res:?}"
        );
    }

    // 2. Non-TTY stdin/stdout must be refused even with clean env.
    let mut reader = Cursor::new(b"y\n".to_vec());
    let mut writer = Vec::new();
    let non_tty = prov.run(
        &ProvisionRequest {
            project_root: None,
            allow_home_root: false,
            categories: vec!["core-secops".to_string()],
        },
        &ProvisionEnv {
            is_stdin_tty: false,
            is_stdout_tty: true,
            env_vars: Vec::new(),
            host_os: "windows".to_string(),
            dry_run: true,
            available_managers: None,
        },
        &mut reader,
        &mut writer,
    );
    assert!(matches!(non_tty, Err(ProvisionError::NonInteractiveTty(_))));

    // 3. Git worktree tests (dirty refused, clean + TTY + dry-run succeeds).
    let tmp = TempDir::new("prov_git");
    let repo = tmp.path.join("repo");
    fs::create_dir_all(&repo).unwrap();
    let git = |args: &[&str]| {
        let st = Command::new("git")
            .args(args)
            .current_dir(&repo)
            .status()
            .expect("run git");
        assert!(st.success(), "git {args:?} failed");
    };
    git(&["init", "-q"]);
    git(&["config", "user.email", "test@example.com"]);
    git(&["config", "user.name", "Fabrica Test"]);
    fs::write(repo.join("Cargo.toml"), "[package]\nname=\"demo\"\n").unwrap();
    git(&["add", "Cargo.toml"]);
    git(&["commit", "-q", "-m", "initial"]);

    // Modify tracked file -> dirty tracked worktree MUST be refused!
    fs::write(repo.join("Cargo.toml"), "[package]\nname=\"dirty\"\n").unwrap();
    let mut r_dirty = Cursor::new(b"y\n".to_vec());
    let mut w_dirty = Vec::new();
    let dirty_res = prov.run(
        &ProvisionRequest {
            project_root: Some(repo.clone()),
            allow_home_root: false,
            categories: vec!["core-secops".to_string()],
        },
        &ProvisionEnv {
            is_stdin_tty: true,
            is_stdout_tty: true,
            env_vars: Vec::new(),
            host_os: "windows".to_string(),
            dry_run: true,
            available_managers: None,
        },
        &mut r_dirty,
        &mut w_dirty,
    );
    assert!(
        matches!(dirty_res, Err(ProvisionError::DirtyWorktreePre(_))),
        "dirty tracked worktree must be refused, got {dirty_res:?}"
    );

    // Clean tracked tree + TTY + dry-run + explicit 'y' succeeds.
    git(&["checkout", "--", "Cargo.toml"]);
    let mut r_ok = Cursor::new(b"y\n".to_vec());
    let mut w_ok = Vec::new();
    let ok_res = prov
        .run(
            &ProvisionRequest {
                project_root: Some(repo.clone()),
                allow_home_root: false,
                categories: vec!["core-secops".to_string()],
            },
            &ProvisionEnv {
                is_stdin_tty: true,
                is_stdout_tty: true,
                env_vars: Vec::new(),
                host_os: "windows".to_string(),
                dry_run: true,
                available_managers: None,
            },
            &mut r_ok,
            &mut w_ok,
        )
        .expect("clean interactive dry-run should succeed");
    assert!(!ok_res.cancelled);
    assert!(ok_res.dry_run);
    assert!(!ok_res.steps.is_empty());

    // 4. Real `fabrica provision` binary refuses piped non-TTY & agent env with exit code 1.
    let bin = env!("CARGO_BIN_EXE_fabrica");
    let out = Command::new(bin)
        .args([
            "provision",
            "--project-root",
            repo.to_str().unwrap(),
            "--dry-run",
        ])
        .env("CLAUDECODE", "1")
        .output()
        .expect("spawn fabrica provision");
    assert_eq!(out.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("agent session"), "stderr={stderr}");
    assert!(stderr.contains("fabrica provision"), "stderr={stderr}");

    // 5. Linux distro-consistent manager selection (apt-get vs dnf vs pacman).
    for (bin_name, expected_mgr) in [("apt-get", "apt"), ("dnf", "dnf"), ("pacman", "pacman")] {
        let mut r = Cursor::new(b"y\n".to_vec());
        let mut w = Vec::new();
        let outcome = prov
            .run(
                &ProvisionRequest {
                    project_root: Some(repo.clone()),
                    allow_home_root: false,
                    categories: vec!["rust".to_string(), "cpp".to_string()],
                },
                &ProvisionEnv {
                    is_stdin_tty: true,
                    is_stdout_tty: true,
                    env_vars: Vec::new(),
                    host_os: "linux".to_string(),
                    dry_run: true,
                    available_managers: Some(vec![bin_name.to_string()]),
                },
                &mut r,
                &mut w,
            )
            .expect("linux distro dry-run");
        for os_tool in [
            "rustc",
            "cargo",
            "clang",
            "clang-format",
            "clang-tidy",
            "cmake",
        ] {
            let step = outcome
                .steps
                .iter()
                .find(|s| s.tool == os_tool)
                .unwrap_or_else(|| panic!("missing step for {os_tool}"));
            assert_eq!(
                step.manager, expected_mgr,
                "on Linux host with {bin_name}, tool '{os_tool}' must select {expected_mgr}, got {}",
                step.manager
            );
        }
    }
}
