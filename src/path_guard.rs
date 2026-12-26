//! Shared repository path-containment and Windows path-hygiene guard (`PathGuard`).
//!
//! First principles: centralises canonical root containment (`is_within_root`),
//! Windows device-prefix & reserved DOS device-name checks, NTFS `.git`/`.sigillum`
//! alias detection, and safe report output path resolution so `ecosystems`,
//! `audit`, and `baseline` enforce identical fail-closed path invariants.

use std::fs;
use std::path::{Component, Path, PathBuf};

use crate::velum::root::{has_ntfs_ads, normalize_separators, strip_verbatim_prefix};

/// Namespace type grouping Fabrica's shared repository path-safety helpers.
pub struct PathGuard;

impl PathGuard {
    /// Validates and prepares a report output path strictly contained within `project_root`,
    /// refusing Windows device prefixes, reserved DOS device names, NTFS ADS, `..`,
    /// `.git`/`.sigillum` internals (including NTFS trailing dot/space aliases), and symlinks.
    pub fn ensure_contained_output_path(
        project_root: &Path,
        out_path: &Path,
    ) -> Result<PathBuf, String> {
        ensure_contained_output_path(project_root, out_path)
    }
}

/// Verifies `candidate` stays strictly inside `canon_root` on component boundaries.
pub fn is_within_root(candidate: &Path, canon_root: &Path) -> bool {
    let c = normalize_separators(candidate);
    let r = normalize_separators(canon_root);
    let r_trim = r.trim_end_matches('/');
    let (c_cmp, r_cmp) = if cfg!(windows) {
        (c.to_ascii_lowercase(), r_trim.to_ascii_lowercase())
    } else {
        (c, r_trim.to_string())
    };
    c_cmp == r_cmp
        || c_cmp
            .strip_prefix(&r_cmp)
            .is_some_and(|rest| rest.starts_with('/'))
}

/// Returns `true` when `raw` begins with a Windows verbatim/device namespace prefix
/// (`\\?\`, `\\.\`, `//?/`, `//./`, `\??\`, `/??/`).
pub fn has_windows_device_prefix(raw: &str) -> bool {
    let b = raw.as_bytes();
    let match_ns = |bs: &[u8; 3], fs: &[u8; 3]| {
        b.len() >= 3
            && (&b[..3] == bs || &b[..3] == fs)
            && (b.len() == 3 || b[3] == b'\\' || b[3] == b'/')
    };
    match_ns(br"\\?", b"//?")
        || match_ns(br"\\.", b"//.")
        || (b.len() >= 4 && (&b[..4] == br"\??\" || &b[..4] == b"/??/"))
}

/// Returns `Some(".git" | ".sigillum")` when `seg` targets a protected internal directory
/// after stripping ADS suffixes and NTFS trailing ASCII spaces/dots (case-insensitive).
pub fn forbidden_internal_dir(seg: &str) -> Option<&'static str> {
    let base = seg
        .split(':')
        .next()
        .unwrap_or("")
        .trim_end_matches([' ', '.']);
    if base.eq_ignore_ascii_case(".git") {
        Some(".git")
    } else if base.eq_ignore_ascii_case(".sigillum") {
        Some(".sigillum")
    } else {
        None
    }
}

/// Returns `true` when `seg` matches a Windows reserved DOS device name (`CON`, `PRN`,
/// `AUX`, `NUL`, `COM1..9`, `LPT1..9`, `CONIN$`, `CONOUT$`, `CLOCK$`), with or without
/// file extensions, ADS suffixes, or trailing dots/spaces.
pub fn is_reserved_dos_device_segment(seg: &str) -> bool {
    let trimmed = seg
        .split(':')
        .next()
        .unwrap_or("")
        .trim_end_matches([' ', '.']);
    let stem = trimmed
        .split('.')
        .next()
        .unwrap_or("")
        .trim_end_matches(' ');
    let b = stem.as_bytes();
    (b.len() == 3
        && ["CON", "PRN", "AUX", "NUL"]
            .iter()
            .any(|d| stem.eq_ignore_ascii_case(d)))
        || (b.len() == 4
            && (b[..3].eq_ignore_ascii_case(b"COM") || b[..3].eq_ignore_ascii_case(b"LPT"))
            && matches!(b[3], b'1'..=b'9'))
        || ["CONIN$", "CONOUT$", "CLOCK$"]
            .iter()
            .any(|d| stem.eq_ignore_ascii_case(d))
}

/// Validates and prepares a report output path strictly contained within `project_root`.
pub fn ensure_contained_output_path(
    project_root: &Path,
    out_path: &Path,
) -> Result<PathBuf, String> {
    let raw = out_path.to_string_lossy();
    if raw.trim().is_empty() || raw.contains('\0') {
        return Err("audit output path is empty or contains NUL".to_string());
    }
    if has_windows_device_prefix(&raw) {
        return Err(format!(
            "refusing Windows device prefix in audit output path '{raw}'"
        ));
    }
    if has_ntfs_ads(out_path) {
        return Err(format!("refusing NTFS alternate data stream path '{raw}'"));
    }
    for comp in out_path.components() {
        if matches!(comp, Component::ParentDir) {
            return Err(format!(
                "refusing path traversal ('..') in audit output path '{raw}'"
            ));
        }
    }
    let canon_root = fs::canonicalize(project_root)
        .map(|p| strip_verbatim_prefix(&p))
        .map_err(|e| format!("failed to canonicalize project root: {e}"))?;
    let rel_segments = extract_contained_rel_segments(&canon_root, out_path)?;
    ensure_contained_target(&canon_root, &rel_segments)
}

fn check_safe_segment(seg: &str, context: &str) -> Result<(), String> {
    if let Some(dir) = forbidden_internal_dir(seg) {
        return Err(format!(
            "refusing audit output path inside {dir} internals: '{context}'"
        ));
    }
    if is_reserved_dos_device_segment(seg) {
        return Err(format!(
            "refusing Windows reserved DOS device name '{seg}' in audit output path '{context}'"
        ));
    }
    Ok(())
}

fn check_safe_path_components(path: &Path) -> Result<(), String> {
    let ctx = normalize_separators(path);
    for comp in path.components() {
        if let Component::Normal(s) = comp {
            check_safe_segment(&s.to_string_lossy(), &ctx)?;
        }
    }
    Ok(())
}

fn extract_contained_rel_segments(
    canon_root: &Path,
    out_path: &Path,
) -> Result<Vec<String>, String> {
    let raw_str = out_path.to_string_lossy();
    if has_windows_device_prefix(&raw_str) {
        return Err(format!(
            "refusing Windows device prefix in audit output path '{raw_str}'"
        ));
    }
    let raw_target = if out_path.is_absolute() {
        let stripped = strip_verbatim_prefix(out_path);
        #[cfg(target_os = "macos")]
        {
            let s = normalize_separators(&stripped);
            if s.starts_with("/tmp/")
                || s == "/tmp"
                || s.starts_with("/var/")
                || s == "/var"
                || s.starts_with("/etc/")
                || s == "/etc"
            {
                PathBuf::from(format!("/private{s}"))
            } else {
                stripped
            }
        }
        #[cfg(not(target_os = "macos"))]
        {
            stripped
        }
    } else {
        canon_root.join(out_path)
    };
    let norm_root = normalize_separators(canon_root);
    let root_trim = norm_root.trim_end_matches('/');
    let norm_target = normalize_separators(&raw_target);
    let (t_cmp, r_cmp) = if cfg!(windows) {
        (
            norm_target.to_ascii_lowercase(),
            root_trim.to_ascii_lowercase(),
        )
    } else {
        (norm_target.clone(), root_trim.to_string())
    };
    let rest_len = if let Some(rest) = t_cmp.strip_prefix(&r_cmp) {
        if let Some(after_slash) = rest.strip_prefix('/') {
            after_slash.len()
        } else {
            return Err(format!(
                "refusing audit output path escaping project root: '{}'",
                out_path.display()
            ));
        }
    } else {
        return Err(format!(
            "refusing audit output path outside project root: '{}'",
            out_path.display()
        ));
    };
    let rel = &norm_target[norm_target.len() - rest_len..];
    let segs: Vec<String> = rel
        .split('/')
        .filter(|s| !s.is_empty() && *s != ".")
        .map(str::to_string)
        .collect();
    if segs.is_empty() {
        return Err("audit output path must name a file inside project root".to_string());
    }
    for seg in &segs {
        check_safe_segment(seg, &raw_str)?;
    }
    Ok(segs)
}

fn ensure_contained_target(canon_root: &Path, segments: &[String]) -> Result<PathBuf, String> {
    let mut cur = canon_root.to_path_buf();
    for (idx, seg) in segments.iter().enumerate() {
        check_safe_segment(seg, seg)?;
        cur.push(seg);
        let is_last = idx + 1 == segments.len();
        let mut exists = false;
        match fs::symlink_metadata(&cur) {
            Ok(meta) => {
                exists = true;
                if meta.file_type().is_symlink() {
                    return Err(format!(
                        "refusing symlink component '{}' in audit output path",
                        normalize_separators(&cur)
                    ));
                }
                if is_last && meta.is_dir() {
                    return Err(format!(
                        "refusing directory audit output target '{}'",
                        normalize_separators(&cur)
                    ));
                }
                if is_last && !meta.file_type().is_file() {
                    return Err(format!(
                        "refusing non-regular audit output target '{}'",
                        normalize_separators(&cur)
                    ));
                }
                if !is_last && !meta.is_dir() {
                    return Err(format!(
                        "audit output parent '{}' is not a directory",
                        normalize_separators(&cur)
                    ));
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                if !is_last {
                    fs::create_dir(&cur).map_err(|err| {
                        format!(
                            "failed to create audit output directory '{}': {err}",
                            normalize_separators(&cur)
                        )
                    })?;
                    exists = true;
                }
            }
            Err(e) => {
                return Err(format!(
                    "cannot inspect audit output path '{}': {e}",
                    normalize_separators(&cur)
                ));
            }
        }
        if !is_last || exists {
            let canon_cur = fs::canonicalize(&cur)
                .map(|p| strip_verbatim_prefix(&p))
                .map_err(|e| format!("failed to canonicalize '{}': {e}", cur.display()))?;
            if !is_within_root(&canon_cur, canon_root) {
                return Err(format!(
                    "refusing audit output directory escaping project root: '{}'",
                    normalize_separators(&canon_cur)
                ));
            }
            check_safe_path_components(&canon_cur)?;
        }
    }
    Ok(cur)
}

/// Refuses executing untrusted binaries inside `project_root`, shared temporary
/// directories (`/tmp`, `/var/tmp`), or world-writable parent directories during
/// non-git version probing.
pub fn untrusted_probe_binary_reason(
    tool_name: &str,
    active: &str,
    project_root: &Path,
) -> Option<String> {
    if tool_name == "git" {
        return None;
    }
    let canon_bin = fs::canonicalize(Path::new(active)).ok()?;
    if let Ok(canon_root) = fs::canonicalize(project_root) {
        if canon_bin.starts_with(&canon_root) {
            return Some(format!(
                "refusing repo-local untrusted binary '{active}' inside target project_root"
            ));
        }
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let bin_s = canon_bin.to_string_lossy();
        if bin_s.starts_with("/tmp/")
            || bin_s.starts_with("/private/tmp/")
            || bin_s.starts_with("/var/tmp/")
            || bin_s.starts_with("/private/var/tmp/")
        {
            return Some(format!(
                "refusing untrusted binary '{active}' inside shared temporary directory"
            ));
        }
        if let Some(parent) = canon_bin.parent() {
            if let Ok(meta) = fs::metadata(parent) {
                if (meta.mode() & 0o002) != 0 {
                    return Some(format!(
                        "refusing untrusted binary '{active}' inside world-writable directory"
                    ));
                }
            }
        }
    }
    None
}

/// Returns `true` when `path` points to an existing regular executable file.
pub fn is_executable_file(path: &Path) -> bool {
    let Ok(meta) = fs::metadata(path) else {
        return false;
    };
    if !meta.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        (meta.permissions().mode() & 0o111) != 0
    }
    #[cfg(windows)]
    {
        has_windows_exe_ext(path)
    }
    #[cfg(not(any(unix, windows)))]
    {
        true
    }
}

#[cfg(windows)]
fn has_windows_exe_ext(path: &Path) -> bool {
    let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
        return false;
    };
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "exe" | "cmd" | "bat" | "com"
    )
}

/// Returns `true` when `cand` is a standard Unix OS `sg` (set-group) binary
/// (`/usr/bin/sg`, `/bin/sg`, `/usr/sbin/sg`, `/sbin/sg`) that must never be
/// confused with `ast-grep`'s optional `sg` alias.
pub fn is_system_os_sg_path(tool_name: &str, bin_name: &str, cand: &Path) -> bool {
    if tool_name != "ast-grep" || !bin_name.eq_ignore_ascii_case("sg") {
        return false;
    }
    #[cfg(unix)]
    {
        const OS_SG_PATHS: &[&str] = &["/usr/bin/sg", "/bin/sg", "/usr/sbin/sg", "/sbin/sg"];
        let raw = normalize_separators(cand);
        if OS_SG_PATHS.contains(&raw.as_str()) {
            return true;
        }
        if let Ok(canon) = fs::canonicalize(cand) {
            let c = normalize_separators(&canon);
            if OS_SG_PATHS.contains(&c.as_str()) {
                return true;
            }
        }
        false
    }
    #[cfg(not(unix))]
    {
        let _ = cand;
        false
    }
}

/// Returns `true` when an `ast-grep` probe ran a binary named `sg` whose output
/// identifies an unrelated OS `sg` tool (such as `util-linux` or `shadow-utils`)
/// rather than `ast-grep`.
pub fn is_unrelated_sg_probe(
    tool_name: &str,
    active_path: &str,
    exit_code: i32,
    version_line: Option<&str>,
) -> bool {
    if tool_name != "ast-grep" {
        return false;
    }
    let is_sg_stem = Path::new(active_path)
        .file_stem()
        .and_then(|s| s.to_str())
        .is_some_and(|s| s.eq_ignore_ascii_case("sg"));
    if !is_sg_stem {
        return false;
    }
    let line_lc = version_line.unwrap_or("").trim().to_ascii_lowercase();
    if line_lc.contains("util-linux") || line_lc.contains("shadow") {
        return true;
    }
    if exit_code != 0 {
        return !line_lc.contains("ast-grep");
    }
    let looks_like_ast_grep = line_lc.contains("ast-grep")
        || line_lc
            .strip_prefix("sg ")
            .is_some_and(|rest| rest.trim_start().starts_with(|c: char| c.is_ascii_digit()));
    !looks_like_ast_grep
}
