//! Combined Suite #1 regression tests for Fabrica:
//! - C1-RT-4 [P0]: Case-insensitive `GIT_*` scrubbing (`GIT_CONFIG_COUNT` ->
//!   `core.fsmonitor`), `GIT_CONFIG_NOSYSTEM=1`, `GIT_CONFIG_GLOBAL=NUL`, and
//!   trusted OS `git.exe` resolution immune to poisoned `PATH` `git.cmd`/`git.bat`
//!   across `ready`, `probe`, `audit`, `baseline`, and `provision` git helpers.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use fabrica::git_exec::GitExec;
use fabrica::provision::verify_clean_tracked_worktree;
use fabrica::velum::crypto::id_hex;
use fabrica::velum::json::JsonValue;

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("fabrica-c1-{tag}-{}", id_hex(6)));
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn run_git(dir: &Path, args: &[&str]) {
    let out = Command::new(GitExec::system_git().expect("trusted system git"))
        .args(args)
        .current_dir(dir)
        .env("GIT_AUTHOR_NAME", "Fabrica C1")
        .env("GIT_AUTHOR_EMAIL", "c1@fabrica.local")
        .env("GIT_COMMITTER_NAME", "Fabrica C1")
        .env("GIT_COMMITTER_EMAIL", "c1@fabrica.local")
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "git {args:?} failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn c1_rt_4_git_config_count_fsmonitor_and_poisoned_path_never_execute() {
    let tmp = TempDir::new("rt4");
    let repo = tmp.0.join("repo");
    let poison_dir = tmp.0.join("poison_bin");
    fs::create_dir_all(repo.join("src")).unwrap();
    fs::create_dir_all(&poison_dir).unwrap();

    run_git(&repo, &["init", "-q"]);
    run_git(&repo, &["config", "user.email", "c1@fabrica.local"]);
    run_git(&repo, &["config", "user.name", "Fabrica C1"]);
    fs::write(
        repo.join("Cargo.toml"),
        "[package]\nname = \"demo\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    )
    .unwrap();
    fs::write(repo.join("src/lib.rs"), "pub fn ok() -> u32 { 1 }\n").unwrap();
    run_git(&repo, &["add", "-A"]);
    run_git(&repo, &["commit", "-q", "-m", "init"]);

    // Verify provision's clean-worktree check works through GitExec too.
    assert!(verify_clean_tracked_worktree(&repo).is_ok());

    let fsmonitor_canary = tmp.0.join("fsmonitor_canary.txt");
    let path_canary = tmp.0.join("path_git_canary.txt");

    #[cfg(windows)]
    let fsmonitor_cmd = format!(
        "cmd /c echo HIT >> \"{}\"",
        fsmonitor_canary.to_string_lossy()
    );
    #[cfg(not(windows))]
    let fsmonitor_cmd = format!("sh -c 'echo HIT >> \"{}\"'", fsmonitor_canary.display());

    #[cfg(windows)]
    {
        fs::write(
            poison_dir.join("git.cmd"),
            format!(
                "@echo off\r\necho PWN > \"{}\"\r\nexit /b 1\r\n",
                path_canary.display()
            ),
        )
        .unwrap();
        fs::write(
            poison_dir.join("git.bat"),
            format!(
                "@echo off\r\necho PWN > \"{}\"\r\nexit /b 1\r\n",
                path_canary.display()
            ),
        )
        .unwrap();
    }
    #[cfg(not(windows))]
    {
        use std::os::unix::fs::PermissionsExt;
        let fake = poison_dir.join("git");
        fs::write(
            &fake,
            format!(
                "#!/bin/sh\necho PWN > \"{}\"\nexit 1\n",
                path_canary.display()
            ),
        )
        .unwrap();
        let mut perms = fs::metadata(&fake).unwrap().permissions();
        perms.set_mode(0o755);
        fs::set_permissions(&fake, perms).unwrap();
    }

    let orig_path = std::env::var_os("PATH").unwrap_or_default();
    let mut dirs = vec![poison_dir];
    dirs.extend(std::env::split_paths(&orig_path));
    let poisoned_path = std::env::join_paths(dirs).unwrap();

    let bin = env!("CARGO_BIN_EXE_fabrica");
    let root_s = repo.to_string_lossy().into_owned();
    for args in [
        vec![
            "ready".to_string(),
            "--json".into(),
            "--project-root".into(),
            root_s.clone(),
        ],
        vec![
            "probe".to_string(),
            "--json".into(),
            "--wait-ms".into(),
            "1500".into(),
            "--project-root".into(),
            root_s.clone(),
        ],
        vec![
            "audit".to_string(),
            "--json".into(),
            "--wait-ms".into(),
            "1500".into(),
            "--project-root".into(),
            root_s.clone(),
        ],
        vec![
            "baseline".to_string(),
            "--check".into(),
            "--json".into(),
            "--project-root".into(),
            root_s.clone(),
        ],
    ] {
        let out = Command::new(bin)
            .args(&args)
            .env("PATH", &poisoned_path)
            .env("GIT_CONFIG_COUNT", "1")
            .env("GIT_CONFIG_KEY_0", "core.fsmonitor")
            .env("GIT_CONFIG_VALUE_0", &fsmonitor_cmd)
            .env("git_dir", tmp.0.join("nonexistent_git_dir"))
            .env("GIT_CONFIG_PARAMETERS", "'core.fsmonitor=echo PWN'")
            .stdin(Stdio::null())
            .output()
            .unwrap();
        assert_eq!(
            out.status.code(),
            Some(0),
            "cmd={args:?} stdout={} stderr={}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        if args[0] == "ready" {
            let parsed = JsonValue::parse(String::from_utf8_lossy(&out.stdout).trim()).unwrap();
            assert_eq!(
                parsed.get("health").and_then(JsonValue::as_str),
                Some("READY")
            );
        }
    }

    assert!(
        !fsmonitor_canary.exists(),
        "C1-RT-4 regression: core.fsmonitor executed via GIT_CONFIG_COUNT!"
    );
    assert!(
        !path_canary.exists(),
        "C1-RT-4 regression: poisoned PATH git.cmd executed!"
    );
}

#[test]
fn c2_e2e_1_git_exec_preserves_windows_system_autocrlf_and_respects_local_config() {
    let tmp = TempDir::new("c2-autocrlf");
    let repo = tmp.0.join("repo");
    fs::create_dir_all(&repo).unwrap();
    run_git(&repo, &["init", "-q"]);
    let git = GitExec::system_git().expect("trusted system git");

    // 1. Without local core.autocrlf, Windows system autocrlf is preserved under GIT_CONFIG_NOSYSTEM=1.
    let out_default = GitExec::run_output(&repo, &["config", "--get", "core.autocrlf"]).unwrap();
    #[cfg(windows)]
    {
        let expected = fabrica::velum::git_union::windows_system_autocrlf_arg(&git, &repo)
            .and_then(|s| s.strip_prefix("core.autocrlf=").map(str::to_string));
        let got = String::from_utf8_lossy(&out_default.stdout)
            .trim()
            .to_string();
        if let Some(exp) = expected {
            assert!(out_default.status.success());
            assert_eq!(got, exp);
        }
    }
    #[cfg(not(windows))]
    let _ = (&git, out_default);

    // 2. Explicit local core.autocrlf=false and input must never be clobbered.
    for local_val in ["false", "input"] {
        run_git(&repo, &["config", "--local", "core.autocrlf", local_val]);
        let out = GitExec::run_output(&repo, &["config", "--get", "core.autocrlf"]).unwrap();
        assert!(out.status.success());
        assert_eq!(
            String::from_utf8_lossy(&out.stdout).trim(),
            local_val,
            "local core.autocrlf={local_val} must not be overridden"
        );
    }
}
