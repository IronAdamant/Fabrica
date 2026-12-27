//! Integration and unit tests for `fabrica preflight` and read-only MCP `fabrica_preflight`.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use fabrica::cli::CliRunner;
use fabrica::mcp::FabricaMcpHandler;
use fabrica::preflight::{classify_clippy_failure, parse_wsl_distro_list};
use fabrica::preflight_exec::PreflightExec;
use fabrica::preflight_opts::PreflightOptions;
use fabrica::preflight_plan::{resolve_target_matrix, toolchain_channel_is_installed};
use fabrica::velum::compact::DEFAULT_MAX_BYTES;
use fabrica::velum::crypto::id_hex;
use fabrica::velum::json::JsonValue;
use fabrica::velum::mcp::{handle_jsonrpc_line, Access};
use fabrica::velum::os_tools::ToolLedgerState;

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(tag: &str) -> Self {
        let path = std::env::temp_dir().join(format!("fabrica_preflight_{tag}_{}", id_hex(8)));
        fs::create_dir_all(&path).expect("create temp dir");
        Self { path }
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn write_rust_fixture(dir: &Path, name: &str, lib_rs: &str) {
    fs::create_dir_all(dir.join("src")).expect("create src");
    fs::write(
        dir.join("Cargo.toml"),
        format!("[package]\nname = \"{name}\"\nversion = \"0.1.0\"\nedition = \"2021\"\n"),
    )
    .expect("write Cargo.toml");
    fs::write(dir.join("src").join("lib.rs"), lib_rs).expect("write lib.rs");
}

fn run_cli(args: &[&str]) -> (u8, String, String) {
    let owned: Vec<String> = args.iter().map(|s| (*s).to_string()).collect();
    let mut out = Vec::new();
    let mut err = Vec::new();
    let code = CliRunner::run_with_io(&owned, &mut out, &mut err);
    (
        code,
        String::from_utf8_lossy(&out).into_owned(),
        String::from_utf8_lossy(&err).into_owned(),
    )
}

#[test]
fn target_matrix_aliases_and_arch_no_rustup_fallback() {
    let req = vec!["windows".into(), "macos".into(), "linux".into()];
    let win_gnu = resolve_target_matrix(
        &req,
        "x86_64-pc-windows-gnu",
        &[
            "x86_64-pc-windows-gnu".into(),
            "aarch64-apple-darwin".into(),
            "x86_64-unknown-linux-gnu".into(),
        ],
    );
    assert_eq!(
        win_gnu,
        vec![
            "x86_64-pc-windows-gnu",
            "aarch64-apple-darwin",
            "x86_64-unknown-linux-gnu",
        ]
    );

    // Arch Linux without rustup (pacman -S rust): only host target installed.
    let arch_sys = resolve_target_matrix(
        &req,
        "x86_64-unknown-linux-gnu",
        &["x86_64-unknown-linux-gnu".into()],
    );
    assert_eq!(
        arch_sys,
        vec![
            "x86_64-pc-windows-msvc",
            "aarch64-apple-darwin",
            "x86_64-unknown-linux-gnu",
        ]
    );

    let installed = vec![
        "stable-x86_64-pc-windows-gnu (default)".into(),
        "1.83.0-x86_64-pc-windows-gnu (active)".into(),
    ];
    assert!(toolchain_channel_is_installed("1.83.0", &installed));
    assert!(toolchain_channel_is_installed("stable", &installed));
    assert!(!toolchain_channel_is_installed("1.99.9", &installed));
}

#[test]
fn clippy_classifier_wsl_decoder_and_script_builder() {
    let (s1, _, f1) = classify_clippy_failure(
        "error[E0463]: can't find crate for `core`\n  = note: the `aarch64-apple-darwin` target may not be installed",
        "aarch64-apple-darwin",
        true,
        true,
    );
    assert_eq!(s1, ToolLedgerState::NotInstalled);
    assert_eq!(
        f1.as_deref(),
        Some("rustup target add aarch64-apple-darwin")
    );

    let (s2, _, _) = classify_clippy_failure(
        "error: failed to run custom build command for `openssl-sys`\nCould not find directory of OpenSSL",
        "x86_64-unknown-linux-gnu",
        true,
        true,
    );
    assert_eq!(s2, ToolLedgerState::UnsupportedEnv);

    let (s3, msg3, _) = classify_clippy_failure(
        "error: variable does not need to be mutable\n  --> src/lib.rs:4:9",
        "aarch64-apple-darwin",
        true,
        true,
    );
    assert_eq!(s3, ToolLedgerState::Fail);
    assert!(msg3.contains("does not need to be mutable"));

    let utf16: Vec<u8> = "Ubuntu\r\n"
        .encode_utf16()
        .flat_map(|u| u.to_le_bytes())
        .collect();
    assert_eq!(PreflightExec::decode_wsl_bytes(&utf16).trim(), "Ubuntu");
    let mut with_bom = vec![0xFF, 0xFE];
    with_bom.extend_from_slice(&utf16);
    assert_eq!(PreflightExec::decode_wsl_bytes(&with_bom).trim(), "Ubuntu");
    assert_eq!(
        parse_wsl_distro_list("\u{feff}Ubuntu\r\n\r\nArch\n"),
        vec!["Ubuntu", "Arch"]
    );

    let script = PreflightExec::build_wsl_test_script(true, true, true, true);
    assert!(script.contains("wslpath -a -u \"$1\""));
    assert!(script.contains("CARGO_TARGET_DIR=\"$TDIR/target\""));
    assert!(script.contains("cargo test --workspace --locked --no-fail-fast"));
    assert!(script.contains("XDG_CONFIG_HOME="));

    let fmt_diff = "Diff in src/lib.rs at line 10:\n-    error: None,\n+    error: Some(1),\n";
    let diag = fabrica::preflight::extract_diagnostic_line(fmt_diff).unwrap();
    assert!(diag.starts_with("Diff in src/lib.rs"), "diag={diag}");
}

#[test]
fn cli_option_validation_and_help() {
    let (code, out, _) = run_cli(&["preflight", "--help"]);
    assert_eq!(code, 0);
    assert!(out.contains("fabrica preflight"));

    let (c_both, _, err_both) =
        run_cli(&["preflight", "--project-root", "a", "--workspace-dir", "b"]);
    assert_eq!(c_both, 2);
    assert!(err_both.contains("cannot specify both"));

    let (c_repos, _, err_repos) = run_cli(&["preflight", "--repos", "foo"]);
    assert_eq!(c_repos, 2);
    assert!(err_repos.contains("--repos requires --workspace-dir"));

    assert!(PreflightOptions::parse_cli(&["--checks".into(), "bogus".into()]).is_err());
    assert!(PreflightOptions::parse_cli(&["--targets".into(), "../bad".into()]).is_err());
    assert!(PreflightOptions::parse_cli(&["--jobs".into(), "0".into()]).is_err());
    assert!(PreflightOptions::parse_cli(&["--wsl-distro".into(), ";rm".into()]).is_err());
}

#[test]
fn catches_fmt_drift_and_cross_os_cfg_warning_then_passes_when_fixed() {
    let tmp = TempDir::new("fmt_cfg");
    let repo = tmp.path.join("cfg_demo");
    let bad_lib = "\
pub fn value() -> u32 {
#[cfg(unix)]
{
let mut unused_unix = 42;
return unused_unix;
}
#[cfg(windows)]
{
let mut unused_win = 42;
return unused_win;
}
#[cfg(not(any(unix, windows)))]
{
42
}
}
";
    write_rust_fixture(&repo, "cfg_demo", bad_lib);

    let (code, out, err) = run_cli(&[
        "preflight",
        "--project-root",
        repo.to_str().unwrap(),
        "--checks",
        "fmt,clippy",
        "--targets",
        "windows,macos,linux",
        "--json",
        "--verbose",
    ]);
    assert_eq!(
        code, 1,
        "expected preflight failure, stdout={out} stderr={err}"
    );
    let val = JsonValue::parse(out.trim()).expect("valid json");
    assert_eq!(
        val.get("command").and_then(JsonValue::as_str),
        Some("preflight")
    );
    let failures = val
        .get("failures")
        .and_then(JsonValue::as_array)
        .expect("failures array");
    assert!(
        failures
            .iter()
            .any(|f| f.get("check").and_then(JsonValue::as_str) == Some("fmt")),
        "fmt drift must appear in failures[]: {out}"
    );
    assert!(
        failures
            .iter()
            .any(|f| f.get("check").and_then(JsonValue::as_str) == Some("clippy")),
        "clippy warning must appear in failures[]: {out}"
    );

    // Now fix formatting and remove unused `mut` across all OS branches.
    let good_lib = "\
pub fn value() -> u32 {
    42
}
";
    fs::write(repo.join("src").join("lib.rs"), good_lib).expect("write fixed lib.rs");
    let (code2, out2, err2) = run_cli(&[
        "preflight",
        "--project-root",
        repo.to_str().unwrap(),
        "--checks",
        "fmt,clippy",
        "--targets",
        "windows,macos,linux",
        "--json",
        "--verbose",
    ]);
    assert_eq!(
        code2, 0,
        "expected clean preflight, stdout={out2} stderr={err2}"
    );
    let val2 = JsonValue::parse(out2.trim()).expect("valid json");
    assert_eq!(
        val2.get("summary")
            .and_then(|s| s.get("fail"))
            .and_then(JsonValue::as_u64),
        Some(0)
    );
}

#[test]
fn clean_home_isolates_test_env_and_catches_host_home_assumptions() {
    let tmp = TempDir::new("clean_home");
    let repo = tmp.path.join("home_demo");
    let lib = "\
#[cfg(test)]
mod tests {
    use std::path::Path;

    #[test]
    fn sees_isolated_empty_clean_home() {
        let home = std::env::var(\"HOME\")
            .or_else(|_| std::env::var(\"USERPROFILE\"))
            .expect(\"HOME or USERPROFILE must be set\");
        assert!(
            home.contains(\"fabrica-preflight-home-\"),
            \"expected isolated clean home, got {home}\"
        );
        assert!(Path::new(&home).is_dir());
        assert!(!Path::new(&home).join(\".gitconfig\").exists());
        let xdg = std::env::var(\"XDG_CONFIG_HOME\").expect(\"XDG_CONFIG_HOME must be set\");
        assert!(xdg.contains(\"fabrica-preflight-home-\"));
    }
}
";
    write_rust_fixture(&repo, "home_demo", lib);

    let (code, out, err) = run_cli(&[
        "preflight",
        "--project-root",
        repo.to_str().unwrap(),
        "--checks",
        "test",
        "--clean-home",
        "--json",
        "--verbose",
    ]);
    assert_eq!(code, 0, "stdout={out} stderr={err}");
    let val = JsonValue::parse(out.trim()).expect("json");
    assert_eq!(
        val.get("clean_home").and_then(JsonValue::as_bool),
        Some(true)
    );
    assert_eq!(
        val.get("summary")
            .and_then(|s| s.get("pass"))
            .and_then(JsonValue::as_u64),
        Some(1)
    );

    // Verify clean-home RAII guard removed its ephemeral home directory (zero temp leak).
    let marker_file = repo.join("seen_home.txt");
    let lib_record = format!(
        "#[cfg(test)]\nmod tests {{\n    #[test]\n    fn record_home() {{\n        let h = std::env::var(\"HOME\").or_else(|_| std::env::var(\"USERPROFILE\")).unwrap();\n        std::fs::write({:?}, &h).unwrap();\n    }}\n}}\n",
        marker_file.to_str().unwrap()
    );
    fs::write(repo.join("src").join("lib.rs"), lib_record).unwrap();
    let (c2, o2, e2) = run_cli(&[
        "preflight",
        "--project-root",
        repo.to_str().unwrap(),
        "--checks",
        "test",
        "--clean-home",
        "--json",
    ]);
    assert_eq!(c2, 0, "stdout={o2} stderr={e2}");
    let seen_home = fs::read_to_string(&marker_file).expect("read recorded clean home");
    assert!(
        seen_home.contains("fabrica-preflight-home-"),
        "expected isolated clean home path, got {seen_home}"
    );
    assert!(
        !Path::new(seen_home.trim()).exists(),
        "CleanHomeGuard must delete ephemeral dir after test completes: {seen_home}"
    );
}

#[test]
fn missing_target_reports_not_installed_and_strict_targets_fails_gate() {
    let tmp = TempDir::new("missing_target");
    let repo = tmp.path.join("target_demo");
    write_rust_fixture(&repo, "target_demo", "pub fn ok() -> u8 { 1 }\n");
    let bogus_target = "riscv64gc-unknown-none-elf";

    let (code_default, out_default, err_default) = run_cli(&[
        "preflight",
        "--project-root",
        repo.to_str().unwrap(),
        "--checks",
        "clippy",
        "--targets",
        bogus_target,
        "--json",
        "--verbose",
    ]);
    assert_eq!(code_default, 0, "stdout={out_default} stderr={err_default}");
    let v1 = JsonValue::parse(out_default.trim()).expect("json");
    assert_eq!(
        v1.get("summary")
            .and_then(|s| s.get("not_installed"))
            .and_then(JsonValue::as_u64),
        Some(1)
    );
    let ledger = v1.get("ledger").and_then(JsonValue::as_array).unwrap();
    assert_eq!(
        ledger[0].get("state").and_then(JsonValue::as_str),
        Some("NOT_INSTALLED")
    );
    assert!(ledger[0]
        .get("fix")
        .and_then(JsonValue::as_str)
        .unwrap_or("")
        .contains(bogus_target));

    let (code_strict, out_strict, _) = run_cli(&[
        "preflight",
        "--project-root",
        repo.to_str().unwrap(),
        "--checks",
        "clippy",
        "--targets",
        bogus_target,
        "--strict-targets",
        "--json",
        "--verbose",
    ]);
    assert_eq!(code_strict, 1, "strict-targets must fail: {out_strict}");
    let v2 = JsonValue::parse(out_strict.trim()).expect("json");
    assert_eq!(
        v2.get("failures")
            .and_then(JsonValue::as_array)
            .map(<[JsonValue]>::len),
        Some(1)
    );
}

#[test]
fn catches_macos_only_cfg_warning_from_non_macos_host() {
    let tmp = TempDir::new("macos_only_cfg");
    let repo = tmp.path.join("mac_bug");
    let lib = "\
pub fn platform_id() -> u32 {
    #[cfg(target_os = \"macos\")]
    {
        let mut mac_only_unused_mut = 7;
        mac_only_unused_mut
    }
    #[cfg(not(target_os = \"macos\"))]
    {
        7
    }
}
";
    write_rust_fixture(&repo, "mac_bug", lib);

    let (code, out, err) = run_cli(&[
        "preflight",
        "--project-root",
        repo.to_str().unwrap(),
        "--checks",
        "clippy",
        "--targets",
        "windows,macos,linux",
        "--json",
        "--verbose",
    ]);
    let val = JsonValue::parse(out.trim()).unwrap_or_else(|e| {
        panic!("invalid json ({e}): stdout={out} stderr={err}");
    });
    let ledger = val.get("ledger").and_then(JsonValue::as_array).unwrap();
    let mac_row = ledger
        .iter()
        .find(|e| {
            e.get("target")
                .and_then(JsonValue::as_str)
                .is_some_and(|t| t.contains("apple-darwin"))
        })
        .expect("macos clippy row must exist");
    let mac_state = mac_row.get("state").and_then(JsonValue::as_str).unwrap();
    if mac_state == "FAIL" {
        assert_eq!(code, 1, "macos-only cfg bug must fail preflight: {out}");
        assert!(
            mac_row
                .get("summary")
                .and_then(JsonValue::as_str)
                .unwrap_or("")
                .contains("mutable"),
            "expected unused_mut diagnostic: {mac_row:?}"
        );
    } else {
        // Fresh CI runners without cross-targets installed must report honest NOT_INSTALLED.
        assert_eq!(mac_state, "NOT_INSTALLED", "unexpected mac state: {out}");
    }
}

#[test]
fn workspace_dir_discovers_rust_git_repos_and_refuses_home_root() {
    let tmp = TempDir::new("workspace");
    let ws = tmp.path.join("ws");
    let repo_a = ws.join("repo_a");
    let notes = ws.join("notes_only");
    let uninit = ws.join("no_git_rust");
    fs::create_dir_all(&notes).unwrap();
    write_rust_fixture(&repo_a, "repo_a", "pub fn a() -> u8 {\n    1\n}\n");
    write_rust_fixture(&uninit, "uninit", "pub fn u() -> u8 {\n    2\n}\n");
    let st = Command::new("git")
        .args(["init", "-q"])
        .current_dir(&repo_a)
        .status()
        .expect("git init");
    assert!(st.success());

    let (code, out, err) = run_cli(&[
        "preflight",
        "--workspace-dir",
        ws.to_str().unwrap(),
        "--checks",
        "fmt,embed",
        "--json",
        "--verbose",
    ]);
    assert_eq!(code, 0, "stdout={out} stderr={err}");
    let val = JsonValue::parse(out.trim()).expect("json");
    assert_eq!(
        val.get("summary")
            .and_then(|s| s.get("repos_checked"))
            .and_then(JsonValue::as_u64),
        Some(1)
    );
    assert_eq!(
        val.get("summary")
            .and_then(|s| s.get("pass"))
            .and_then(JsonValue::as_u64),
        Some(1)
    );
    assert_eq!(
        val.get("summary")
            .and_then(|s| s.get("not_run"))
            .and_then(JsonValue::as_u64),
        Some(1)
    );

    // Missing repo name in --repos fails loudly instead of silently returning green.
    let (mc, _, merr) = run_cli(&[
        "preflight",
        "--workspace-dir",
        ws.to_str().unwrap(),
        "--repos",
        "repo_a,nonexistent_repo",
        "--checks",
        "fmt",
    ]);
    assert_eq!(mc, 1, "missing --repos entry must fail: {merr}");
    assert!(merr.contains("nonexistent_repo"), "merr={merr}");

    // Refuses $HOME / filesystem root on --workspace-dir.
    for forbidden in [r"C:\", "/", r"C:\Users\alice", "/home/carol"] {
        let (fc, _, ferr) =
            run_cli(&["preflight", "--workspace-dir", forbidden, "--checks", "fmt"]);
        assert_eq!(
            fc, 1,
            "must refuse forbidden workspace '{forbidden}': {ferr}"
        );
    }
}

#[test]
fn fabrica_preflight_mcp_is_readonly_compact_and_enforces_schema() {
    let tmp = TempDir::new("mcp_pf");
    let repo = tmp.path.join("mcp_repo");
    write_rust_fixture(&repo, "mcp_repo", "pub fn hi() -> u8 {\n    7\n}\n");
    let handler = FabricaMcpHandler::new();

    let call = |args: JsonValue| -> JsonValue {
        let req = JsonValue::object(vec![
            ("jsonrpc", JsonValue::Str("2.0".into())),
            ("id", JsonValue::Int(1)),
            ("method", JsonValue::Str("tools/call".into())),
            (
                "params",
                JsonValue::object(vec![
                    ("name", JsonValue::Str("fabrica_preflight".into())),
                    ("arguments", args),
                ]),
            ),
        ])
        .to_json_string();
        let resp = handle_jsonrpc_line(&handler, Access::ReadOnly, &req).expect("response");
        JsonValue::parse(&resp).expect("valid json")
    };

    // 1. additionalProperties: false rejects remote/wsl/clean_home/unknown.
    for extra in ["remote", "wsl", "clean_home", "bogus"] {
        let r = call(JsonValue::object(vec![
            (
                "project_root",
                JsonValue::Str(repo.to_str().unwrap().into()),
            ),
            (extra, JsonValue::Bool(true)),
        ]));
        assert_eq!(
            r.get("result")
                .and_then(|x| x.get("isError"))
                .and_then(JsonValue::as_bool),
            Some(true),
            "extra param '{extra}' must be rejected: {r:?}"
        );
    }

    // 2. CLI-only checks (`test`, `wsl`) are policy-denied on MCP.
    for denied in ["test", "wsl"] {
        let r = call(JsonValue::object(vec![
            (
                "project_root",
                JsonValue::Str(repo.to_str().unwrap().into()),
            ),
            (
                "checks",
                JsonValue::Array(vec![JsonValue::Str(denied.into())]),
            ),
        ]));
        let txt = r.to_json_string();
        assert!(
            txt.contains("policy_denied"),
            "MCP must policy-deny '{denied}': {txt}"
        );
    }

    // 3. $HOME / root refused over MCP.
    let home_r = call(JsonValue::object(vec![(
        "project_root",
        JsonValue::Str("/home/carol".into()),
    )]));
    assert!(home_r.to_json_string().contains("policy_denied"));

    // 4. Valid static read-only check succeeds and stays <= 2048 bytes in compact mode.
    let ok_r = call(JsonValue::object(vec![
        (
            "project_root",
            JsonValue::Str(repo.to_str().unwrap().into()),
        ),
        (
            "checks",
            JsonValue::Array(vec![
                JsonValue::Str("fmt".into()),
                JsonValue::Str("embed".into()),
            ]),
        ),
    ]));
    let payload_text = ok_r
        .get("result")
        .and_then(|r| r.get("content"))
        .and_then(JsonValue::as_array)
        .and_then(|a| a.first())
        .and_then(|c| c.get("text"))
        .and_then(JsonValue::as_str)
        .expect("payload text");
    assert!(
        payload_text.len() <= DEFAULT_MAX_BYTES,
        "MCP compact payload {} > {}",
        payload_text.len(),
        DEFAULT_MAX_BYTES
    );
    let parsed = JsonValue::parse(payload_text).expect("payload json");
    assert_eq!(
        parsed
            .get("summary")
            .and_then(|s| s.get("pass"))
            .and_then(JsonValue::as_u64),
        Some(1)
    );
}

#[test]
fn auto_detects_velum_embed_on_fabrica_and_handles_wsl_honestly() {
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let (code, out, err) = run_cli(&[
        "preflight",
        "--project-root",
        manifest_dir.to_str().unwrap(),
        "--checks",
        "embed",
        "--json",
        "--verbose",
    ]);
    assert_eq!(code, 0, "stdout={out} stderr={err}");
    let val = JsonValue::parse(out.trim()).expect("json");
    let state = val
        .get("ledger")
        .and_then(JsonValue::as_array)
        .and_then(|a| a.first())
        .and_then(|e| e.get("state"))
        .and_then(JsonValue::as_str);
    assert!(
        matches!(state, Some("PASS") | Some("NOT_INSTALLED")),
        "expected PASS or honest NOT_INSTALLED for src/velum embed, got {state:?}: {out}"
    );

    // WSL check: UNSUPPORTED_ENV on Unix, honest NOT_INSTALLED for absent distro on Windows.
    let (wc, wout, werr) = run_cli(&[
        "preflight",
        "--project-root",
        manifest_dir.to_str().unwrap(),
        "--checks",
        "wsl",
        "--wsl-distro",
        "fabrica-nonexistent-distro-xyz",
        "--json",
        "--verbose",
    ]);
    assert_eq!(wc, 0, "stdout={wout} stderr={werr}");
    let wval = JsonValue::parse(wout.trim()).expect("json");
    let wstate = wval
        .get("ledger")
        .and_then(JsonValue::as_array)
        .and_then(|a| a.first())
        .and_then(|e| e.get("state"))
        .and_then(JsonValue::as_str);
    if cfg!(windows) {
        assert_eq!(wstate, Some("NOT_INSTALLED"), "wout={wout}");
    } else {
        assert_eq!(wstate, Some("UNSUPPORTED_ENV"), "wout={wout}");
    }
}
