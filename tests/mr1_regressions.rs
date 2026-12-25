//! Meta-Adversarial Review #1 regression tests (`MR1-22`).
//!
//! Verifies that `fabrica audit --out-md` / `--out-csv` (`SecOpsAuditor::write_report_file`)
//! unconditionally refuses `.sigillum` internals (including NTFS trailing-dot/space and
//! mixed-case aliases), all Windows reserved DOS device names (`CON`, `PRN`, `AUX`, `NUL`,
//! `COM1..9`, `LPT1..9`, `CONIN$`, `CONOUT$`, `CLOCK$`, with or without extensions or
//! trailing dots/spaces), and Windows device prefixes (`\\?\`, `\\.\`, `//?/`, `//./`, `\??\`),
//! while allowing normal benign report filenames inside `project_root`.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use fabrica::audit::SecOpsAuditor;
use fabrica::cli::CliRunner;
use fabrica::velum::crypto::id_hex;

struct TempRepo {
    path: PathBuf,
}

impl TempRepo {
    fn new(tag: &str) -> Self {
        let path = std::env::temp_dir().join(format!("fabrica_mr1_{tag}_{}", id_hex(8)));
        fs::create_dir_all(&path).expect("create temp dir");
        Self { path }
    }
}

impl Drop for TempRepo {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

#[test]
fn mr1_22_audit_refuses_sigillum_internals_and_ntfs_aliases() {
    let tmp = TempRepo::new("sigillum");
    let repo = tmp.path.join("repo");
    let sigillum = repo.join(".sigillum");
    fs::create_dir_all(&sigillum).expect("create .sigillum");
    let manifest = sigillum.join("spec-lock.manifest");
    let allowlist = sigillum.join("allowlist.json");
    let manifest_orig = b"locked-manifest-v1\n";
    let allowlist_orig = b"{\"entries\":[]}\n";
    fs::write(&manifest, manifest_orig).expect("write manifest");
    fs::write(&allowlist, allowlist_orig).expect("write allowlist");

    for bad_rel in [
        ".sigillum",
        ".sigillum/spec-lock.manifest",
        ".sigillum/allowlist.json",
        ".SIGILLUM/spec-lock.manifest",
        ".Sigillum/foo.md",
        ".sigillum./allowlist.json",
        ".sigillum./spec-lock.manifest",
        ".sigillum /foo",
        ".sigillum. ./allowlist.json",
        "sub/.sigillum/spec-lock.manifest",
        "sub/.sigillum./allowlist.json",
        "sub/.sigillum /report.csv",
    ] {
        let err = SecOpsAuditor::write_report_file(&repo, Path::new(bad_rel), "pwn").unwrap_err();
        assert!(
            err.contains(".sigillum"),
            "expected .sigillum refusal for '{bad_rel}', got: {err}"
        );
    }

    let abs_err = SecOpsAuditor::write_report_file(&repo, &manifest, "pwn").unwrap_err();
    assert!(abs_err.contains(".sigillum"), "got: {abs_err}");

    for (flag, target) in [
        ("--out-md", ".sigillum/spec-lock.manifest"),
        ("--out-csv", ".sigillum./allowlist.json"),
        ("--out-md", ".sigillum /foo"),
        ("--out-csv", ".SIGILLUM/spec-lock.manifest"),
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
        let stderr = String::from_utf8_lossy(&err);
        assert!(stderr.contains(".sigillum"), "stderr={stderr}");
    }

    // Live binary check against `.sigillum./spec-lock.manifest`.
    let bin = env!("CARGO_BIN_EXE_fabrica");
    let live = Command::new(bin)
        .args([
            "audit",
            "--project-root",
            repo.to_str().unwrap(),
            "--out-md",
            ".sigillum./spec-lock.manifest",
            "--wait-ms",
            "500",
        ])
        .output()
        .expect("spawn fabrica");
    assert_eq!(live.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&live.stderr).contains(".sigillum"));

    assert_eq!(fs::read(&manifest).unwrap(), manifest_orig);
    assert_eq!(fs::read(&allowlist).unwrap(), allowlist_orig);
    assert!(!sigillum.join("foo").exists());
}

#[test]
fn mr1_22_audit_refuses_windows_reserved_dos_devices_and_device_prefixes() {
    let tmp = TempRepo::new("dos_dev");
    let repo = tmp.path.join("repo");
    fs::create_dir_all(&repo).expect("create repo");

    let mut device_targets: Vec<String> = vec![
        "CON".into(),
        "con".into(),
        "PRN".into(),
        "AUX".into(),
        "NUL".into(),
        "nul".into(),
        "CONIN$".into(),
        "conin$".into(),
        "CONOUT$".into(),
        "conout$".into(),
        "CLOCK$".into(),
        "clock$".into(),
        "CON.md".into(),
        "NUL.csv".into(),
        "PRN.txt".into(),
        "AUX . ".into(),
        "CON .md".into(),
        "CONIN$.md".into(),
        "CONOUT$.csv.".into(),
        "CLOCK$.md ".into(),
        "reports/CON.md".into(),
        "reports/NUL.csv".into(),
        "reports/CONIN$/audit.md".into(),
        "CON/audit.md".into(),
        "sub/AUX./audit.csv".into(),
    ];
    for n in 1..=9 {
        device_targets.push(format!("COM{n}"));
        device_targets.push(format!("com{n}.md"));
        device_targets.push(format!("reports/COM{n}.csv "));
        device_targets.push(format!("LPT{n}"));
        device_targets.push(format!("lpt{n}.csv"));
        device_targets.push(format!("LPT{n}./audit.md"));
    }

    for bad in &device_targets {
        let err = SecOpsAuditor::write_report_file(&repo, Path::new(bad), "pwn").unwrap_err();
        assert!(
            err.contains("DOS device"),
            "expected DOS device refusal for '{bad}', got: {err}"
        );
    }

    let abs_verb_repo = format!(r"\\?\{}\audit.md", repo.display());
    for bad_prefix in [
        r"\\?\CON",
        r"\\.\NUL",
        r"\\.\PhysicalDrive0",
        r"\\?\GLOBALROOT\Device\Harddisk0",
        "//?/CON",
        "//./NUL",
        r"\??\CON",
        &abs_verb_repo,
    ] {
        let err =
            SecOpsAuditor::write_report_file(&repo, Path::new(bad_prefix), "pwn").unwrap_err();
        assert!(
            err.contains("device prefix"),
            "expected device prefix refusal for '{bad_prefix}', got: {err}"
        );
    }

    for (flag, target) in [
        ("--out-md", "CON"),
        ("--out-csv", "NUL.csv"),
        ("--out-md", "CONIN$.md"),
        ("--out-csv", "CLOCK$"),
        ("--out-md", r"\\?\CON"),
        ("--out-csv", r"\\.\NUL"),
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
    }

    // Benign filenames that merely contain device/sigillum substrings MUST still succeed.
    for ok_rel in [
        "reports/console.md",
        "reports/nullify.csv",
        "reports/sigillum_audit.md",
    ] {
        let written = SecOpsAuditor::write_report_file(&repo, Path::new(ok_rel), "ok")
            .unwrap_or_else(|e| panic!("benign path '{ok_rel}' should succeed, got: {e}"));
        assert!(written.is_file());
    }
}
