//! Greenfield vs. brownfield non-clobbering baseline manager (`BaselineManager`).
//!
//! First principles: every file written under `--apply-missing` is opened
//! strictly via `OpenOptions::new().write(true).create_new(true)` (OS atomic
//! `O_CREAT | O_EXCL`). Even under concurrent file-creation races, an existing
//! brownfield configuration file can NEVER be overwritten. Any symlink component
//! or path escape outside `project_root` causes an immediate fail-closed error.

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Component, Path, PathBuf};

use crate::baseline_templates::{BaselinePack, BaselineTemplate};
use crate::ecosystems::{is_within_root, RepoEcosystems, ResolvedRoot};
use crate::velum::crypto::{id_hex, sha256_hex};
use crate::velum::json::JsonValue;
use crate::velum::root::{normalize_separators, strip_verbatim_prefix};

/// Operation mode for `fabrica baseline`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BaselineMode {
    Check,
    ApplyMissing,
}

impl BaselineMode {
    pub fn as_str(self) -> &'static str {
        match self {
            BaselineMode::Check => "check",
            BaselineMode::ApplyMissing => "apply_missing",
        }
    }
}

/// Per-file outcome recorded in a baseline report.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BaselineFileRecord {
    pub path: String,
    pub status: String,
    pub sha256: Option<String>,
    pub reason: String,
}

impl BaselineFileRecord {
    pub fn to_json(&self) -> JsonValue {
        let hash = match &self.sha256 {
            Some(h) => JsonValue::Str(h.clone()),
            None => JsonValue::Null,
        };
        JsonValue::object(vec![
            ("path", JsonValue::Str(self.path.clone())),
            ("status", JsonValue::Str(self.status.clone())),
            ("sha256", hash),
            ("reason", JsonValue::Str(self.reason.clone())),
        ])
    }
}

/// Complete report emitted by `BaselineManager::run`.
#[derive(Debug, Clone)]
pub struct BaselineReport {
    pub mode: BaselineMode,
    pub project_root: PathBuf,
    pub files: Vec<BaselineFileRecord>,
    pub brownfield_guidance: Option<String>,
}

impl BaselineReport {
    /// Serialises this report matching `spec-project.md` Section 8.3.
    pub fn to_json(&self) -> JsonValue {
        let mut fields = vec![
            ("schema_version", JsonValue::Int(1)),
            ("mode", JsonValue::Str(self.mode.as_str().to_string())),
            (
                "project_root",
                JsonValue::Str(normalize_separators(&self.project_root)),
            ),
            (
                "files",
                JsonValue::Array(self.files.iter().map(BaselineFileRecord::to_json).collect()),
            ),
        ];
        if let Some(guidance) = &self.brownfield_guidance {
            fields.push(("brownfield_guidance", JsonValue::Str(guidance.clone())));
        }
        JsonValue::object(fields)
    }
}

/// Non-clobbering baseline manager using atomic `O_CREAT | O_EXCL` writes.
#[derive(Debug, Default)]
pub struct BaselineManager;

impl BaselineManager {
    /// Creates a baseline manager enforcing `O_CREAT | O_EXCL` non-clobbering writes.
    pub fn new() -> Self {
        Self
    }

    /// Checks or atomically creates missing greenfield baseline files inside `resolved`.
    pub fn run(
        &self,
        resolved: &ResolvedRoot,
        allow_home_root: bool,
        mode: BaselineMode,
    ) -> Result<BaselineReport, String> {
        let canon_root = fs::canonicalize(&resolved.root)
            .map(|p| strip_verbatim_prefix(&p))
            .map_err(|e| format!("failed to canonicalize project root: {e}"))?;
        let ecos = RepoEcosystems::detect(resolved, allow_home_root)?;

        let mut records = Vec::new();
        if let Err(fence_reason) = BaselinePack::clang_format_decision(&ecos) {
            records.push(BaselineFileRecord {
                path: ".clang-format".to_string(),
                status: "fenced_excluded".to_string(),
                sha256: None,
                reason: fence_reason.to_string(),
            });
        }

        let templates = BaselinePack::templates_for(&ecos);
        for tmpl in templates {
            let rec = process_template(&canon_root, &tmpl, mode)?;
            records.push(rec);
        }

        let has_brownfield = records.iter().any(|r| r.status == "preserved_brownfield");
        let brownfield_guidance = if has_brownfield {
            Some(
                "Existing brownfield configs preserved untouched; apply diff-scoped zero-new-warnings ratchets on touched crates/packages/TUs only."
                    .to_string(),
            )
        } else {
            None
        };

        Ok(BaselineReport {
            mode,
            project_root: canon_root,
            files: records,
            brownfield_guidance,
        })
    }
}

/// Validates every path component against traversal and symlink escapes inside `canon_root`.
fn validate_rel_target(canon_root: &Path, rel_path: &str) -> Result<PathBuf, String> {
    if rel_path.is_empty() || rel_path.contains('\0') || rel_path.starts_with('/') {
        return Err(format!("invalid baseline target path '{rel_path}'"));
    }
    let mut cur = canon_root.to_path_buf();
    let segments: Vec<&str> = rel_path.split('/').collect();
    for (idx, seg) in segments.iter().enumerate() {
        if seg.is_empty() || *seg == "." || *seg == ".." {
            return Err(format!("path escape segment rejected in '{rel_path}'"));
        }
        let mut comps = Path::new(seg).components();
        match (comps.next(), comps.next()) {
            (Some(Component::Normal(os)), None) => cur.push(os),
            _ => return Err(format!("non-normal path component in '{rel_path}'")),
        }
        if let Ok(meta) = fs::symlink_metadata(&cur) {
            if meta.file_type().is_symlink() {
                return Err(format!(
                    "refusing symlink component '{}' inside project root",
                    normalize_separators(&cur)
                ));
            }
            let is_last = idx + 1 == segments.len();
            if !is_last && !meta.is_dir() {
                return Err(format!(
                    "parent path '{}' is not a directory",
                    normalize_separators(&cur)
                ));
            }
            if is_last && meta.is_dir() {
                return Err(format!(
                    "target baseline path '{}' is a directory",
                    normalize_separators(&cur)
                ));
            }
            if is_last && !meta.file_type().is_file() {
                return Err(format!(
                    "refusing non-regular baseline target '{}'",
                    normalize_separators(&cur)
                ));
            }
        }
    }
    Ok(cur)
}

/// Ensures every intermediate directory exists without traversing any symlink.
fn ensure_safe_parents(canon_root: &Path, rel_path: &str) -> Result<(), String> {
    let parts: Vec<&str> = rel_path.split('/').collect();
    if parts.len() <= 1 {
        return Ok(());
    }
    let mut cur = canon_root.to_path_buf();
    for seg in &parts[..parts.len() - 1] {
        cur.push(seg);
        match fs::symlink_metadata(&cur) {
            Ok(meta) => {
                if meta.file_type().is_symlink() {
                    return Err(format!(
                        "refusing symlink parent directory '{}'",
                        normalize_separators(&cur)
                    ));
                }
                if !meta.is_dir() {
                    return Err(format!(
                        "parent '{}' exists and is not a directory",
                        normalize_separators(&cur)
                    ));
                }
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => match fs::create_dir(&cur) {
                Ok(()) => {}
                Err(err) if err.kind() == io::ErrorKind::AlreadyExists => {
                    let meta = fs::symlink_metadata(&cur).map_err(|m| {
                        format!(
                            "cannot inspect concurrent baseline directory '{}': {m}",
                            normalize_separators(&cur)
                        )
                    })?;
                    if meta.file_type().is_symlink() || !meta.is_dir() {
                        return Err(format!(
                            "refusing non-directory or symlink parent '{}'",
                            normalize_separators(&cur)
                        ));
                    }
                }
                Err(err) => {
                    return Err(format!(
                            "failed to create baseline directory '{}' (check read-only filesystem/permissions): {err}",
                            normalize_separators(&cur)
                        ));
                }
            },
            Err(e) => {
                return Err(format!(
                    "cannot inspect baseline directory '{}': {e}",
                    normalize_separators(&cur)
                ));
            }
        }
        let canon_cur = fs::canonicalize(&cur)
            .map(|p| strip_verbatim_prefix(&p))
            .map_err(|e| format!("failed to canonicalize '{}': {e}", cur.display()))?;
        if !is_within_root(&canon_cur, canon_root) {
            return Err(format!(
                "baseline directory '{}' escapes project root",
                normalize_separators(&canon_cur)
            ));
        }
    }
    Ok(())
}

fn read_sha256_stamp(path: &Path) -> Result<String, String> {
    let bytes = fs::read(path)
        .map_err(|e| format!("failed to read '{}': {e}", normalize_separators(path)))?;
    Ok(format!("sha256:{}", sha256_hex(&bytes)))
}

fn process_template(
    canon_root: &Path,
    tmpl: &BaselineTemplate,
    mode: BaselineMode,
) -> Result<BaselineFileRecord, String> {
    let target = validate_rel_target(canon_root, tmpl.rel_path)?;
    match fs::symlink_metadata(&target) {
        Ok(meta) => {
            if meta.file_type().is_symlink() {
                return Err(format!("refusing symlink target '{}'", tmpl.rel_path));
            }
            if !meta.file_type().is_file() {
                return Err(format!("refusing non-regular target '{}'", tmpl.rel_path));
            }
            let digest = read_sha256_stamp(&target)?;
            let reason = match mode {
                BaselineMode::Check => {
                    "existing brownfield file untouched (diff-scoped ratchet recommended)"
                }
                BaselineMode::ApplyMissing => "existing brownfield file untouched (O_CREAT|O_EXCL)",
            };
            return Ok(BaselineFileRecord {
                path: tmpl.rel_path.to_string(),
                status: "preserved_brownfield".to_string(),
                sha256: Some(digest),
                reason: reason.to_string(),
            });
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => {
            return Err(format!("cannot inspect '{}': {e}", tmpl.rel_path));
        }
    }

    if mode == BaselineMode::Check {
        return Ok(BaselineFileRecord {
            path: tmpl.rel_path.to_string(),
            status: "missing_greenfield".to_string(),
            sha256: None,
            reason: format!("missing greenfield baseline: {}", tmpl.description),
        });
    }

    ensure_safe_parents(canon_root, tmpl.rel_path)?;
    // Write complete bytes into a unique sibling temp file and publish atomically via
    // `fs::hard_link` so `AlreadyExists` race losers can NEVER observe a 0-byte torn file.
    let parent = target.parent().ok_or_else(|| {
        format!(
            "baseline target '{}' has no parent directory",
            tmpl.rel_path
        )
    })?;
    let fname = target
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("baseline");
    let tmp_path = parent.join(format!(
        ".{fname}.fabrica-tmp-{}-{}",
        std::process::id(),
        id_hex(8)
    ));
    let write_res = (|| -> io::Result<()> {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp_path)?;
        file.write_all(tmpl.content.as_bytes())?;
        file.flush()?;
        Ok(())
    })();
    if let Err(e) = write_res {
        let _ = fs::remove_file(&tmp_path);
        return Err(format!(
            "failed writing baseline '{}' (check read-only FS/disk space): {e}",
            tmpl.rel_path
        ));
    }
    if let Err(e) = validate_rel_target(canon_root, tmpl.rel_path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(e);
    }
    let link_res = fs::hard_link(&tmp_path, &target);
    let _ = fs::remove_file(&tmp_path);
    match link_res {
        Ok(()) => {
            let digest = format!("sha256:{}", sha256_hex(tmpl.content.as_bytes()));
            Ok(BaselineFileRecord {
                path: tmpl.rel_path.to_string(),
                status: "created_greenfield".to_string(),
                sha256: Some(digest),
                reason: "missing greenfield baseline created atomically".to_string(),
            })
        }
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
            let _ = validate_rel_target(canon_root, tmpl.rel_path)?;
            let digest = read_sha256_stamp(&target)?;
            Ok(BaselineFileRecord {
                path: tmpl.rel_path.to_string(),
                status: "preserved_brownfield".to_string(),
                sha256: Some(digest),
                reason: "existing brownfield file untouched (O_CREAT|O_EXCL race)".to_string(),
            })
        }
        Err(e) => Err(format!(
            "failed to publish baseline '{}' atomically (read-only FS or permission denied): {e}",
            tmpl.rel_path
        )),
    }
}
