use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use fabrica::catalog::{EcosystemKind, ToolCatalog};
use fabrica::ecosystems::{resolve_project_root, RepoEcosystems};
use fabrica::probe::{ProbeEnv, ToolchainProber};
use fabrica::velum::crypto::id_hex;
use fabrica::velum::os_tools::ToolLedgerState;

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(prefix: &str) -> Self {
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
        let path = base.join(format!("fabrica_{prefix}_{}", id_hex(8)));
        fs::create_dir_all(&path).expect("create temp dir");
        Self { path }
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn create_fake_executable(dir: &Path, base: &str, version_text: &str) -> PathBuf {
    #[cfg(windows)]
    {
        let p = dir.join(format!("{base}.cmd"));
        fs::write(&p, format!("@echo off\r\necho {version_text}\r\n")).expect("write cmd");
        p
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let p = dir.join(base);
        fs::write(&p, format!("#!/bin/sh\necho \"{version_text}\"\n")).expect("write sh");
        let mut perms = fs::metadata(&p).unwrap().permissions();
        perms.set_mode(0o755);
        fs::set_permissions(&p, perms).unwrap();
        p
    }
}

#[test]
fn detects_all_ten_ecosystems_including_untracked_files_in_git_repo() {
    let tmp = TempDir::new("ecos");
    let repo = tmp.path.join("repo");
    fs::create_dir_all(&repo).unwrap();

    // Initialise a real git repository and leave manifests UNTRACKED to verify Law G4 git_union.
    let status = Command::new("git")
        .args(["init", "-q"])
        .current_dir(&repo)
        .status()
        .expect("git init");
    assert!(status.success());

    for rel in [
        "Cargo.toml",
        "CMakeLists.txt",
        "go.mod",
        "App.csproj",
        "pyproject.toml",
        "composer.json",
        "package.json",
        "Dockerfile",
        "shaders/pass.wgsl",
        "infra/main.tf",
    ] {
        let full = repo.join(rel);
        if let Some(p) = full.parent() {
            fs::create_dir_all(p).unwrap();
        }
        fs::write(&full, "# fixture\n").unwrap();
    }

    let resolved = resolve_project_root(Some(&repo), false, true).expect("resolve git root");
    let detected = RepoEcosystems::detect(&resolved, false).expect("detect ecosystems");
    assert_eq!(
        detected.ecosystems,
        EcosystemKind::ALL.to_vec(),
        "must detect all 10 ecosystems over Law G4 untracked working-tree union"
    );
}

#[test]
fn probes_path_and_user_local_dirs_detects_shadowing_and_reports_not_installed() {
    let tmp = TempDir::new("shadow");
    let repo = tmp.path.join("repo");
    let path_a = tmp.path.join("path_a");
    let user_local = tmp.path.join("user_local_bin");
    let missing_dir = tmp.path.join("does_not_exist");
    fs::create_dir_all(&repo).unwrap();
    fs::create_dir_all(&path_a).unwrap();
    fs::create_dir_all(&user_local).unwrap();
    fs::write(repo.join("Cargo.toml"), "[package]\nname=\"demo\"\n").unwrap();
    fs::write(repo.join("CMakeLists.txt"), "project(demo)\n").unwrap();

    // Two distinct executables for `clang` (one in PATH, one in user-local bin) => SHADOWED.
    create_fake_executable(&path_a, "clang", "clang version 19.1.0-path");
    create_fake_executable(&user_local, "clang", "clang version 18.0.0-user");
    // Single executable strictly in user-local bin (not in PATH) => FOUND, NOT shadowed.
    create_fake_executable(&user_local, "trivy", "Version: 0.58.0");
    // On Unix, also drop a dangling symlink named `gitleaks` to ensure zero panics.
    #[cfg(unix)]
    {
        let _ = std::os::unix::fs::symlink(tmp.path.join("nonexistent"), path_a.join("gitleaks"));
    }

    let catalog = ToolCatalog::load().expect("load catalog");
    let resolved = resolve_project_root(Some(&repo), false, false).expect("resolve root");
    let env = ProbeEnv {
        path_dirs: vec![path_a.clone(), missing_dir],
        user_local_dirs: vec![user_local.clone()],
        host_os: if cfg!(windows) {
            "windows".to_string()
        } else {
            "linux".to_string()
        },
        wait_ms: 5_000,
        probe_versions: true,
    };

    let report = ToolchainProber::new(&catalog)
        .probe(&resolved, false, &env)
        .expect("probe");

    // 1. `clang` flagged as shadowed with 2 distinct paths.
    let clang = report
        .tool_ledger
        .iter()
        .find(|t| t.tool == "clang")
        .expect("clang entry");
    assert_eq!(clang.status, ToolLedgerState::Pass);
    assert!(clang.path_shadowing, "duplicate clang must flag shadowing");
    assert_eq!(clang.all_paths.len(), 2);
    assert!(
        report.shadowed_tools.iter().any(|s| s.tool == "clang"),
        "shadowed_tools must list clang"
    );

    // 2. `trivy` discovered inside user-local bin dir even when absent from PATH.
    let trivy = report
        .tool_ledger
        .iter()
        .find(|t| t.tool == "trivy")
        .expect("trivy entry");
    assert_eq!(trivy.status, ToolLedgerState::Pass);
    assert!(!trivy.path_shadowing);
    assert_eq!(trivy.version.as_deref(), Some("Version: 0.58.0"));

    // 3. Absent binary (`ast-grep`) reports honest NOT_INSTALLED (never false PASS).
    let ast_grep = report
        .tool_ledger
        .iter()
        .find(|t| t.tool == "ast-grep")
        .expect("ast-grep entry");
    assert_eq!(ast_grep.status, ToolLedgerState::NotInstalled);
    assert!(ast_grep.active_path.is_none());

    // 4. Same dir appearing in BOTH PATH and user_local_dirs must NOT falsely flag shadowing.
    let dedup_env = ProbeEnv {
        path_dirs: vec![user_local.clone()],
        user_local_dirs: vec![user_local],
        host_os: env.host_os.clone(),
        wait_ms: 5_000,
        probe_versions: false,
    };
    let dedup_report = ToolchainProber::new(&catalog)
        .probe(&resolved, false, &dedup_env)
        .expect("dedup probe");
    let trivy_dedup = dedup_report
        .tool_ledger
        .iter()
        .find(|t| t.tool == "trivy")
        .expect("trivy dedup");
    assert!(
        !trivy_dedup.path_shadowing,
        "identical canonical path across PATH and user_local_dirs must not false-flag shadowing"
    );
}

#[test]
fn reports_unsupported_env_for_mismatched_host_os() {
    let tmp = TempDir::new("unsupported");
    let repo = tmp.path.join("repo");
    fs::create_dir_all(&repo).unwrap();
    let catalog = ToolCatalog::load().expect("catalog");
    let resolved = resolve_project_root(Some(&repo), false, false).expect("root");
    let env = ProbeEnv {
        path_dirs: Vec::new(),
        user_local_dirs: Vec::new(),
        host_os: "plan9".to_string(),
        wait_ms: 1_000,
        probe_versions: false,
    };
    let report = ToolchainProber::new(&catalog)
        .probe(&resolved, false, &env)
        .expect("probe");
    assert!(
        report
            .tool_ledger
            .iter()
            .all(|t| t.status == ToolLedgerState::UnsupportedEnv),
        "unknown host OS must report UNSUPPORTED_ENV honestly"
    );
}

#[test]
fn failing_and_hanging_shims_respect_bounded_wait_ms() {
    let tmp = TempDir::new("bounded_wait");
    let repo = tmp.path.join("repo");
    let bin_dir = tmp.path.join("bin");
    fs::create_dir_all(&repo).unwrap();
    fs::create_dir_all(&bin_dir).unwrap();

    // 1. Failing shim on `git` (ordered first in catalog, exits 1) -> Fail.
    // 2. Slow shim on `lychee` (exceeds wait_ms=300) -> killed on timeout (Fail).
    // 3. Subsequent binary `typos` (ordered after `lychee`) -> NotRun once budget exhausted.
    #[cfg(windows)]
    {
        fs::write(bin_dir.join("git.cmd"), "@echo off\r\nexit /b 1\r\n").unwrap();
        fs::write(
            bin_dir.join("lychee.cmd"),
            "@echo off\r\nping -n 6 127.0.0.1 >nul\r\n",
        )
        .unwrap();
        fs::write(bin_dir.join("typos.cmd"), "@echo off\r\necho typos 1.0\r\n").unwrap();
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        for (name, body) in [
            ("git", "#!/bin/sh\nexit 1\n"),
            ("lychee", "#!/bin/sh\nsleep 5\n"),
            ("typos", "#!/bin/sh\necho typos 1.0\n"),
        ] {
            let p = bin_dir.join(name);
            fs::write(&p, body).unwrap();
            let mut perms = fs::metadata(&p).unwrap().permissions();
            perms.set_mode(0o755);
            fs::set_permissions(&p, perms).unwrap();
        }
    }

    let catalog = ToolCatalog::load().expect("catalog");
    let resolved = resolve_project_root(Some(&repo), false, false).expect("root");
    let env = ProbeEnv {
        path_dirs: vec![bin_dir],
        user_local_dirs: Vec::new(),
        host_os: if cfg!(windows) {
            "windows".to_string()
        } else {
            "linux".to_string()
        },
        wait_ms: 900,
        probe_versions: true,
    };

    let started = std::time::Instant::now();
    let report = ToolchainProber::new(&catalog)
        .probe(&resolved, false, &env)
        .expect("probe");
    assert!(
        started.elapsed().as_secs() < 5,
        "bounded wait_ms must prevent hanging shims from blocking probe"
    );

    let git = report.tool_ledger.iter().find(|t| t.tool == "git").unwrap();
    assert_eq!(git.status, ToolLedgerState::Fail);

    let lychee = report
        .tool_ledger
        .iter()
        .find(|t| t.tool == "lychee")
        .unwrap();
    assert_eq!(lychee.status, ToolLedgerState::Fail);
    assert!(
        lychee.evidence.contains("timed out"),
        "expected timeout evidence, got: {}",
        lychee.evidence
    );

    let typos = report
        .tool_ledger
        .iter()
        .find(|t| t.tool == "typos")
        .unwrap();
    assert_eq!(typos.status, ToolLedgerState::NotRun);
}

#[test]
fn distinct_alias_names_do_not_false_flag_shadowing_and_windows_skips_posix_sh_shims() {
    let tmp = TempDir::new("alias_and_win_shim");
    let repo = tmp.path.join("repo");
    let dir1 = tmp.path.join("dir1");
    let dir2 = tmp.path.join("dir2");
    fs::create_dir_all(&repo).unwrap();
    fs::create_dir_all(&dir1).unwrap();
    fs::create_dir_all(&dir2).unwrap();
    fs::write(repo.join("package.json"), "{}\n").unwrap();
    fs::write(repo.join("pyproject.toml"), "[project]\nname=\"demo\"\n").unwrap();

    // Case 1: Both alias names (`ast-grep` + `sg` and `python3` + `python`) in ONE clean dir
    // must NOT false-flag `path_shadowing`.
    create_fake_executable(&dir1, "ast-grep", "ast-grep 0.30.0");
    create_fake_executable(&dir1, "sg", "ast-grep 0.30.0");
    create_fake_executable(&dir1, "python3", "Python 3.12.7");
    create_fake_executable(&dir1, "python", "Python 3.12.7");

    // Case 2: Windows extensionless POSIX `#!/usr/bin/env sh` shim beside `npm.cmd` in one dir
    // must pick `npm.cmd` (PASS) and NOT flag `path_shadowing`.
    #[cfg(windows)]
    {
        fs::write(dir1.join("npm"), "#!/usr/bin/env sh\necho posix\n").unwrap();
        create_fake_executable(&dir1, "npm", "10.9.0");
    }

    let catalog = ToolCatalog::load().expect("catalog");
    let resolved = resolve_project_root(Some(&repo), false, false).expect("root");
    let host_os = if cfg!(windows) { "windows" } else { "linux" };
    let env_clean = ProbeEnv {
        path_dirs: vec![dir1.clone()],
        user_local_dirs: Vec::new(),
        host_os: host_os.to_string(),
        wait_ms: 5_000,
        probe_versions: true,
    };
    let clean = ToolchainProber::new(&catalog)
        .probe(&resolved, false, &env_clean)
        .expect("probe clean");

    let sg = clean
        .tool_ledger
        .iter()
        .find(|t| t.tool == "ast-grep")
        .unwrap();
    assert_eq!(sg.status, ToolLedgerState::Pass);
    assert!(
        !sg.path_shadowing,
        "distinct aliases ast-grep + sg in one dir must NOT flag shadowing"
    );

    let py = clean
        .tool_ledger
        .iter()
        .find(|t| t.tool == "python")
        .unwrap();
    assert_eq!(py.status, ToolLedgerState::Pass);
    assert!(
        !py.path_shadowing,
        "distinct aliases python3 + python in one dir must NOT flag shadowing"
    );

    #[cfg(windows)]
    {
        let npm = clean.tool_ledger.iter().find(|t| t.tool == "npm").unwrap();
        assert_eq!(npm.status, ToolLedgerState::Pass);
        assert_eq!(npm.version.as_deref(), Some("10.9.0"));
        assert!(
            npm.active_path
                .as_deref()
                .unwrap_or("")
                .ends_with("npm.cmd"),
            "Windows must select npm.cmd over extensionless POSIX sh script: {:?}",
            npm.active_path
        );
        assert!(
            !npm.path_shadowing,
            "extensionless POSIX npm + npm.cmd in one dir must NOT flag shadowing"
        );
    }

    // Case 3: Duplicate SAME binary name `ast-grep` across dir1 and dir2 MUST flag shadowing.
    create_fake_executable(&dir2, "ast-grep", "ast-grep 0.29.0");
    let env_shadow = ProbeEnv {
        path_dirs: vec![dir1, dir2],
        user_local_dirs: Vec::new(),
        host_os: host_os.to_string(),
        wait_ms: 5_000,
        probe_versions: false,
    };
    let shadowed = ToolchainProber::new(&catalog)
        .probe(&resolved, false, &env_shadow)
        .expect("probe shadow");
    let sg_sh = shadowed
        .tool_ledger
        .iter()
        .find(|t| t.tool == "ast-grep")
        .unwrap();
    assert!(
        sg_sh.path_shadowing,
        "dir1/ast-grep + dir2/ast-grep MUST flag shadowing"
    );
    assert_eq!(sg_sh.all_paths.len(), 2);
}

#[test]
fn f2_version_probe_forwards_custom_toolchain_env_and_scrubs_secrets() {
    let tmp = TempDir::new("f2_toolchain_env");
    let repo = tmp.path.join("repo");
    let bin_dir = tmp.path.join("bin");
    fs::create_dir_all(&repo).unwrap();
    fs::create_dir_all(&bin_dir).unwrap();
    fs::write(repo.join("Cargo.toml"), "[package]\nname=\"demo\"\n").unwrap();

    #[cfg(windows)]
    {
        fs::write(
            bin_dir.join("rustc.cmd"),
            "@echo off\r\necho RH=%RUSTUP_HOME% CH=%CARGO_HOME% SEC=%AWS_SECRET_ACCESS_KEY%\r\n",
        )
        .unwrap();
        fs::write(bin_dir.join("cargo.cmd"), "@echo off\r\necho cargo-ok\r\n").unwrap();
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        for (name, body) in [
            (
                "rustc",
                "#!/bin/sh\necho \"RH=$RUSTUP_HOME CH=$CARGO_HOME SEC=$AWS_SECRET_ACCESS_KEY\"\n",
            ),
            ("cargo", "#!/bin/sh\necho \"cargo-ok\"\n"),
        ] {
            let p = bin_dir.join(name);
            fs::write(&p, body).unwrap();
            let mut perms = fs::metadata(&p).unwrap().permissions();
            perms.set_mode(0o755);
            fs::set_permissions(&p, perms).unwrap();
        }
    }

    let fabrica_bin = env!("CARGO_BIN_EXE_fabrica");
    let out = Command::new(fabrica_bin)
        .args([
            "probe",
            "--json",
            "--verbose",
            "--project-root",
            repo.to_str().unwrap(),
            "--wait-ms",
            "3000",
        ])
        .env("PATH", &bin_dir)
        .env("RUSTUP_HOME", "RH_CUSTOM_OK")
        .env("CARGO_HOME", "CH_CUSTOM_OK")
        .env("AWS_SECRET_ACCESS_KEY", "SUPER_SECRET_MUST_NOT_PASS")
        .output()
        .expect("run fabrica probe");

    assert!(
        out.status.success(),
        "stdout={} stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("RH=RH_CUSTOM_OK"),
        "RUSTUP_HOME must be preserved in version probe, got: {stdout}"
    );
    assert!(
        stdout.contains("CH=CH_CUSTOM_OK"),
        "CARGO_HOME must be preserved in version probe, got: {stdout}"
    );
    assert!(
        !stdout.contains("SUPER_SECRET_MUST_NOT_PASS"),
        "secret env vars must remain scrubbed during version probe"
    );
}

#[test]
fn ast_grep_ignores_unrelated_util_linux_sg_and_accepts_real_sg_alias() {
    let tmp = TempDir::new("ast_grep_sg_collision");
    let repo = tmp.path.join("repo");
    let util_dir = tmp.path.join("util_bin");
    let real_dir = tmp.path.join("real_bin");
    fs::create_dir_all(&repo).unwrap();
    fs::create_dir_all(&util_dir).unwrap();
    fs::create_dir_all(&real_dir).unwrap();
    fs::write(repo.join("Cargo.toml"), "[package]\nname=\"demo\"\n").unwrap();

    // Case 1: Only an unrelated `sg` (e.g. Linux util-linux `sg`) is present -> NOT_INSTALLED.
    create_fake_executable(&util_dir, "sg", "sg from util-linux 2.41.5");
    let catalog = ToolCatalog::load().expect("catalog");
    let resolved = resolve_project_root(Some(&repo), false, false).expect("root");
    let host_os = if cfg!(windows) { "windows" } else { "linux" };
    let env_util = ProbeEnv {
        path_dirs: vec![util_dir],
        user_local_dirs: Vec::new(),
        host_os: host_os.to_string(),
        wait_ms: 5_000,
        probe_versions: true,
    };
    let report_util = ToolchainProber::new(&catalog)
        .probe(&resolved, false, &env_util)
        .expect("probe util-linux sg");
    let entry_util = report_util
        .tool_ledger
        .iter()
        .find(|t| t.tool == "ast-grep")
        .expect("ast-grep entry");
    assert_eq!(
        entry_util.status,
        ToolLedgerState::NotInstalled,
        "util-linux sg must NOT report ast-grep as PASS: {entry_util:?}"
    );
    assert!(entry_util.active_path.is_none());
    assert!(entry_util.version.is_none());
    assert!(!entry_util.path_shadowing);

    // Case 2: A real ast-grep `sg` binary printing `sg 0.25.0` is still accepted as PASS.
    create_fake_executable(&real_dir, "sg", "sg 0.25.0");
    let env_real = ProbeEnv {
        path_dirs: vec![real_dir],
        user_local_dirs: Vec::new(),
        host_os: host_os.to_string(),
        wait_ms: 5_000,
        probe_versions: true,
    };
    let report_real = ToolchainProber::new(&catalog)
        .probe(&resolved, false, &env_real)
        .expect("probe real sg");
    let entry_real = report_real
        .tool_ledger
        .iter()
        .find(|t| t.tool == "ast-grep")
        .expect("ast-grep entry");
    assert_eq!(entry_real.status, ToolLedgerState::Pass);
    assert_eq!(entry_real.version.as_deref(), Some("sg 0.25.0"));
}
