//! Bounded-deadline subprocess execution, clean-home RAII isolation, and WSL
//! decoding helpers for `fabrica preflight` (`PreflightExec`).
//!
//! First principles: every child command runs with an explicit working directory,
//! `env_clear()` + curated non-secret toolchain/OS allowlist, `CARGO_INCREMENTAL=0`,
//! `RUSTUP_AUTO_INSTALL=0`, bounded pipe capture (zero pipe-full deadlocks), and
//! process-tree termination on timeout (`process_group(0)` + `SIGKILL` on Unix;
//! trusted `System32\taskkill.exe /F /T` + `Child::kill()` on Windows).

use std::env;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{mpsc, Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use crate::velum::crypto::id_hex;
use crate::velum::os_tools::{OsToolError, ToolLedgerState, ToolOutput};
use crate::velum::root::strip_verbatim_prefix;

/// Maximum stdout/stderr bytes captured per preflight subprocess (256 KiB).
pub const MAX_PREFLIGHT_OUTPUT_BYTES: usize = 256 * 1024;
const MAX_DEADLINE_HORIZON: Duration = Duration::from_secs(365 * 24 * 60 * 60);
#[cfg(windows)]
const WINDOWS_TASKKILL_WAIT: Duration = Duration::from_millis(3_000);

const SAFE_TOOLCHAIN_ENV: &str = "PATH CARGO_HOME RUSTUP_HOME SystemRoot SystemDrive WINDIR \
    TEMP TMP TMPDIR PATHEXT COMSPEC NUMBER_OF_PROCESSORS PROCESSOR_ARCHITECTURE LANG LC_ALL \
    LC_CTYPE TZ CC CXX AR LIB INCLUDE VSINSTALLDIR VCINSTALLDIR WindowsSdkDir MINGW_PREFIX \
    MSYSTEM DEVELOPER_DIR SDKROOT MACOSX_DEPLOYMENT_TARGET LD_LIBRARY_PATH \
    DYLD_FALLBACK_LIBRARY_PATH PKG_CONFIG_PATH SSL_CERT_FILE SSL_CERT_DIR XDG_RUNTIME_DIR";

const USER_HOME_ENV: &str = "HOME USERPROFILE HOMEDRIVE HOMEPATH APPDATA LOCALAPPDATA \
    XDG_CONFIG_HOME XDG_DATA_HOME XDG_CACHE_HOME XDG_STATE_HOME";

/// Ephemeral isolated home directory cleaned up automatically on `Drop`.
#[derive(Debug)]
pub struct CleanHomeGuard {
    root: PathBuf,
}

impl CleanHomeGuard {
    /// Creates an empty isolated home directory for `--clean-home` test runs.
    ///
    /// On Unix, prefers `XDG_RUNTIME_DIR` or `<real_home>/.cache` over shared `/tmp`
    /// so tools that refuse binaries under `/tmp` continue passing cleanly.
    pub fn create() -> Result<Self, String> {
        let root = select_clean_home_base().join(format!("fabrica-preflight-home-{}", id_hex(8)));
        for sub in [
            "",
            "config",
            "data",
            "cache",
            "state",
            "appdata",
            "localappdata",
        ] {
            let dir = if sub.is_empty() {
                root.clone()
            } else {
                root.join(sub)
            };
            fs::create_dir_all(&dir)
                .map_err(|e| format!("failed to create clean-home dir '{}': {e}", dir.display()))?;
        }
        Ok(Self { root })
    }

    /// Returns clean-home env overrides (real `CARGO_HOME` and `RUSTUP_HOME` stay intact).
    pub fn env_overrides(&self) -> Vec<(String, String)> {
        let p = |sub: &str| {
            let target = if sub.is_empty() {
                self.root.clone()
            } else {
                self.root.join(sub)
            };
            strip_verbatim_prefix(&target)
                .to_string_lossy()
                .into_owned()
        };
        vec![
            ("HOME".into(), p("")),
            ("USERPROFILE".into(), p("")),
            ("APPDATA".into(), p("appdata")),
            ("LOCALAPPDATA".into(), p("localappdata")),
            ("XDG_CONFIG_HOME".into(), p("config")),
            ("XDG_DATA_HOME".into(), p("data")),
            ("XDG_CACHE_HOME".into(), p("cache")),
            ("XDG_STATE_HOME".into(), p("state")),
        ]
    }
}

impl Drop for CleanHomeGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn select_clean_home_base() -> PathBuf {
    let td = env::temp_dir();
    #[cfg(unix)]
    {
        let s = td.to_string_lossy();
        if s == "/tmp" || s.starts_with("/tmp/") || s == "/var/tmp" || s.starts_with("/var/tmp/") {
            if let Some(rt) = env::var_os("XDG_RUNTIME_DIR").filter(|v| !v.is_empty()) {
                let p = PathBuf::from(rt).join("fabrica-preflight");
                if fs::create_dir_all(&p).is_ok() {
                    return p;
                }
            }
            if let Some(home) = env::var_os("HOME").filter(|v| !v.is_empty()) {
                let p = PathBuf::from(home).join(".cache").join("fabrica-preflight");
                if fs::create_dir_all(&p).is_ok() {
                    return p;
                }
            }
        }
    }
    td
}

/// Specification for a bounded preflight subprocess invocation.
#[derive(Debug, Clone)]
pub struct ExecSpec<'a> {
    pub bin: &'a Path,
    pub args: &'a [String],
    pub cwd: &'a Path,
    pub timeout: Duration,
    pub extra_env: &'a [(String, String)],
    pub isolate_home: bool,
    pub preserve_rustup_toolchain: bool,
}

/// Namespace type for bounded preflight subprocess execution and output decoding.
pub struct PreflightExec;

impl PreflightExec {
    /// Resolves host `CARGO_HOME` and `RUSTUP_HOME` before any clean-home override.
    pub fn preserved_rust_homes() -> Vec<(String, String)> {
        let home = env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
            .or_else(|| env::var_os("HOME"))
            .filter(|v| !v.is_empty())
            .map(PathBuf::from);
        [("CARGO_HOME", ".cargo"), ("RUSTUP_HOME", ".rustup")]
            .into_iter()
            .filter_map(|(var, sub)| {
                let path = env::var_os(var)
                    .filter(|v| !v.is_empty())
                    .map(PathBuf::from)
                    .or_else(|| home.as_ref().map(|h| h.join(sub)))?;
                Some((
                    var.to_string(),
                    strip_verbatim_prefix(&path).to_string_lossy().into_owned(),
                ))
            })
            .collect()
    }

    /// Executes `spec` with a cleared environment, explicit `cwd`, capped stdout/stderr
    /// readers, and process-tree termination when `spec.timeout` expires.
    pub fn run(spec: &ExecSpec<'_>) -> Result<ToolOutput, OsToolError> {
        let raw = spec.bin.to_string_lossy();
        if raw.is_empty() || raw.contains('\0') {
            return Err(OsToolError::new(
                ToolLedgerState::Fail,
                "invalid executable path",
            ));
        }
        let clean_bin = strip_verbatim_prefix(spec.bin);
        let clean_cwd = strip_verbatim_prefix(spec.cwd);
        let mut cmd = Command::new(&clean_bin);
        cmd.args(spec.args).current_dir(&clean_cwd).env_clear();
        apply_safe_env(&mut cmd, spec);
        cmd.stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            cmd.process_group(0);
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000);
        }

        let mut child = cmd.spawn().map_err(|e| {
            let st = if e.kind() == std::io::ErrorKind::NotFound {
                ToolLedgerState::NotInstalled
            } else {
                ToolLedgerState::Fail
            };
            OsToolError::new(
                st,
                format!("failed to spawn '{}': {e}", clean_bin.display()),
            )
        })?;
        let pid = child.id();
        let out_cap = child
            .stdout
            .take()
            .map(|p| PipeCapture::spawn(p, MAX_PREFLIGHT_OUTPUT_BYTES));
        let err_cap = child
            .stderr
            .take()
            .map(|p| PipeCapture::spawn(p, MAX_PREFLIGHT_OUTPUT_BYTES));

        let deadline = deadline_after(Instant::now(), spec.timeout);
        let mut timed_out = false;
        let status = loop {
            match child.try_wait() {
                Ok(Some(st)) => break Some(st),
                Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(10)),
                _ => {
                    timed_out = true;
                    kill_process_tree(pid, Some(&mut child));
                    break None;
                }
            }
        };
        let (stdout, stderr) = drain_pipes(out_cap, err_cap, deadline, &mut timed_out, pid);
        let exit_code = if timed_out {
            -1
        } else {
            status.and_then(|s| s.code()).unwrap_or(-1)
        };
        Ok(ToolOutput {
            exit_code,
            stdout,
            stderr,
            timed_out,
        })
    }

    /// Decodes `wsl.exe` output, handling UTF-16LE as well as standard UTF-8.
    pub fn decode_wsl_bytes(raw: &[u8]) -> String {
        if raw.len() >= 2 && raw.len() % 2 == 0 {
            let has_bom = raw[0] == 0xFF && raw[1] == 0xFE;
            let odd_zeros = raw.iter().skip(1).step_by(2).filter(|&&b| b == 0).count();
            if has_bom || odd_zeros * 4 >= raw.len() {
                let start = if has_bom { 2 } else { 0 };
                let u16s: Vec<u16> = raw[start..]
                    .chunks_exact(2)
                    .map(|c| u16::from_le_bytes([c[0], c[1]]))
                    .collect();
                return String::from_utf16_lossy(&u16s).replace('\0', "");
            }
        }
        String::from_utf8_lossy(raw).replace('\0', "")
    }

    /// Resolves trusted `wsl.exe` strictly from Windows `System32` (never caller `PATH`).
    pub fn resolve_wsl_exe() -> Option<PathBuf> {
        #[cfg(windows)]
        {
            [
                Some(PathBuf::from(r"C:\Windows")),
                env::var_os("SystemRoot").map(PathBuf::from),
            ]
            .into_iter()
            .flatten()
            .map(|r| r.join("System32").join("wsl.exe"))
            .find(|p| fs::symlink_metadata(p).is_ok_and(|m| m.file_type().is_file()))
        }
        #[cfg(not(windows))]
        {
            None
        }
    }

    /// Lists installed WSL2 Linux distro names (returns empty on error/timeout).
    pub fn list_wsl_distros(
        wsl: &Path,
        cwd: &Path,
        timeout: Duration,
        wsl_env: &[(String, String)],
    ) -> Vec<String> {
        let args = vec!["--list".to_string(), "--quiet".to_string()];
        let spec = ExecSpec {
            bin: wsl,
            args: &args,
            cwd,
            timeout: timeout.min(Duration::from_secs(5)),
            extra_env: wsl_env,
            isolate_home: false,
            preserve_rustup_toolchain: false,
        };
        match Self::run(&spec) {
            Ok(o) if !o.timed_out && o.exit_code == 0 => Self::decode_wsl_bytes(&o.stdout)
                .lines()
                .map(|l| l.trim().trim_start_matches('\u{feff}'))
                .filter(|l| !l.is_empty())
                .map(str::to_string)
                .collect(),
            _ => Vec::new(),
        }
    }

    /// Builds a POSIX `sh` script receiving the Windows repo path strictly via `$1`
    /// (zero shell interpolation) and isolating Linux `CARGO_TARGET_DIR` (and `HOME`
    /// when `clean_home` is true) onto ephemeral Linux storage.
    pub fn build_wsl_test_script(
        is_workspace: bool,
        has_lock: bool,
        no_fail_fast: bool,
        clean_home: bool,
    ) -> String {
        let mut flags = String::from("test");
        if is_workspace {
            flags.push_str(" --workspace");
        }
        if has_lock {
            flags.push_str(" --locked");
        }
        if no_fail_fast {
            flags.push_str(" --no-fail-fast");
        }
        let home_iso = if clean_home {
            "mkdir -p \"$TDIR/home/cfg\" \"$TDIR/home/data\" \"$TDIR/home/cache\"; \
             export CARGO_HOME=\"${CARGO_HOME:-$HOME/.cargo}\" RUSTUP_HOME=\"${RUSTUP_HOME:-$HOME/.rustup}\"; \
             export HOME=\"$TDIR/home\" XDG_CONFIG_HOME=\"$TDIR/home/cfg\" \
             XDG_DATA_HOME=\"$TDIR/home/data\" XDG_CACHE_HOME=\"$TDIR/home/cache\"; "
        } else {
            ""
        };
        format!(
            "set -e; export PATH=\"$HOME/.cargo/bin:$PATH\"; command -v cargo >/dev/null 2>&1 || exit 127; \
             REPO_WSL=$(wslpath -a -u \"$1\"); TDIR=$(mktemp -d \"${{TMPDIR:-/tmp}}/fabrica-wsl-XXXXXX\"); \
             trap 'rm -rf \"$TDIR\"' EXIT; {home_iso}\
             export CARGO_INCREMENTAL=0 CARGO_TERM_COLOR=never CARGO_TARGET_DIR=\"$TDIR/target\"; \
             cd \"$REPO_WSL\" && exec cargo {flags}"
        )
    }
}

fn apply_safe_env(cmd: &mut Command, spec: &ExecSpec<'_>) {
    for key in SAFE_TOOLCHAIN_ENV.split_whitespace() {
        if let Some(val) = env::var_os(key).filter(|v| !v.is_empty()) {
            cmd.env(key, val);
        }
    }
    if spec.preserve_rustup_toolchain {
        if let Some(val) = env::var_os("RUSTUP_TOOLCHAIN").filter(|v| !v.is_empty()) {
            cmd.env("RUSTUP_TOOLCHAIN", val);
        }
    }
    if env::var_os("PATH").is_none() {
        #[cfg(unix)]
        cmd.env("PATH", "/usr/bin:/bin");
    }
    if !spec.isolate_home {
        for key in USER_HOME_ENV.split_whitespace() {
            if let Some(val) = env::var_os(key).filter(|v| !v.is_empty()) {
                cmd.env(key, val);
            }
        }
    }
    for (k, v) in PreflightExec::preserved_rust_homes() {
        cmd.env(k, v);
    }
    cmd.env("CARGO_INCREMENTAL", "0")
        .env("CARGO_TERM_COLOR", "never")
        .env("RUSTUP_AUTO_INSTALL", "0");
    for (k, v) in spec.extra_env {
        cmd.env(k, v);
    }
}

struct PipeCapture {
    buf: Arc<Mutex<Vec<u8>>>,
    done_rx: mpsc::Receiver<()>,
    handle: thread::JoinHandle<()>,
}

impl PipeCapture {
    fn spawn<R: Read + Send + 'static>(mut reader: R, max_bytes: usize) -> Self {
        let buf = Arc::new(Mutex::new(Vec::new()));
        let shared = Arc::clone(&buf);
        let (tx, done_rx) = mpsc::channel();
        let handle = thread::spawn(move || {
            let mut chunk = [0u8; 8192];
            while let Ok(n) = reader.read(&mut chunk) {
                if n == 0 {
                    break;
                }
                if let Ok(mut g) = shared.lock() {
                    if g.len() < max_bytes {
                        let take = (max_bytes - g.len()).min(n);
                        g.extend_from_slice(&chunk[..take]);
                    }
                }
            }
            let _ = tx.send(());
        });
        Self {
            buf,
            done_rx,
            handle,
        }
    }

    fn finish_by(self, until: Instant) -> (Vec<u8>, bool) {
        let wait = until.saturating_duration_since(Instant::now());
        let done = if wait.is_zero() {
            self.done_rx.try_recv().is_ok()
        } else {
            self.done_rx.recv_timeout(wait).is_ok()
        };
        if done {
            let _ = self.handle.join();
        }
        (self.buf.lock().map(|g| g.clone()).unwrap_or_default(), done)
    }
}

fn drain_pipes(
    out_cap: Option<PipeCapture>,
    err_cap: Option<PipeCapture>,
    deadline: Instant,
    timed_out: &mut bool,
    pid: u32,
) -> (Vec<u8>, Vec<u8>) {
    if *timed_out {
        let grace = deadline_after(Instant::now(), Duration::from_millis(50));
        return (
            out_cap.map(|c| c.finish_by(grace).0).unwrap_or_default(),
            err_cap.map(|c| c.finish_by(grace).0).unwrap_or_default(),
        );
    }
    let (out, out_eof) = out_cap
        .map(|c| c.finish_by(deadline))
        .unwrap_or((Vec::new(), true));
    let (err, err_eof) = err_cap
        .map(|c| c.finish_by(deadline))
        .unwrap_or((Vec::new(), true));
    if !out_eof || !err_eof {
        *timed_out = true;
        kill_process_tree(pid, None);
    } else {
        #[cfg(unix)]
        kill_process_tree(pid, None);
    }
    (out, err)
}

fn deadline_after(now: Instant, timeout: Duration) -> Instant {
    now.checked_add(timeout)
        .or_else(|| now.checked_add(MAX_DEADLINE_HORIZON))
        .unwrap_or(now)
}

fn run_kill_helper(mut cmd: Command, max_wait: Duration) {
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    if let Ok(mut helper) = cmd.spawn() {
        let stop_at = deadline_after(Instant::now(), max_wait);
        loop {
            match helper.try_wait() {
                Ok(Some(_)) => break,
                Ok(None) if Instant::now() < stop_at => thread::sleep(Duration::from_millis(5)),
                _ => {
                    let _ = helper.kill();
                    let _ = helper.wait();
                    break;
                }
            }
        }
    }
}

fn kill_process_tree(pid: u32, child: Option<&mut Child>) {
    #[cfg(windows)]
    {
        if let Some(tk) = [
            Some(PathBuf::from(r"C:\Windows")),
            env::var_os("SystemRoot").map(PathBuf::from),
        ]
        .into_iter()
        .flatten()
        .map(|r| r.join("System32").join("taskkill.exe"))
        .find(|p| fs::symlink_metadata(p).is_ok_and(|m| m.file_type().is_file()))
        {
            let mut cmd = Command::new(tk);
            cmd.args(["/F", "/T", "/PID", &pid.to_string()]);
            run_kill_helper(cmd, WINDOWS_TASKKILL_WAIT);
        }
    }
    #[cfg(unix)]
    {
        let kill_bin = if Path::new("/bin/kill").is_file() {
            "/bin/kill"
        } else {
            "/usr/bin/kill"
        };
        let mut cmd = Command::new(kill_bin);
        cmd.env_clear().args(["-KILL", &format!("-{pid}")]);
        run_kill_helper(cmd, Duration::from_millis(300));
    }
    if let Some(c) = child {
        let _ = c.kill();
        let _ = c.wait();
    }
}
