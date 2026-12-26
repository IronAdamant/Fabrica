//! Repository root resolution and 10-ecosystem manifest classifier (`RepoEcosystems`).
//!
//! First principles: centralises `$HOME`/filesystem-root refusal via `velum::root`
//! and Law G4 working-tree file union discovery via `velum::git_union` (with safe
//! bounded directory walk fallback for pre-`git init` greenfield directories) so
//! `probe`, `baseline`, `ready`, `audit`, and `provision` share one exact denominator.

use std::collections::BTreeSet;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use crate::catalog::EcosystemKind;
use crate::git_exec::GitExec;
pub use crate::path_guard::{
    ensure_contained_output_path, forbidden_internal_dir, has_windows_device_prefix,
    is_reserved_dos_device_segment, is_within_root,
};
use crate::velum::git_union::{normalize_rel_path, GitUnionError};
use crate::velum::root::{
    discover_git_root, normalize_separators, strip_verbatim_prefix, validate_root_path, RootError,
};

/// Fallback non-git directory walk depth cap.
const WALK_MAX_DEPTH: usize = 8;
/// Fallback non-git directory walk entry cap.
const WALK_MAX_FILES: usize = 20_000;

/// Validated project root resolution result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedRoot {
    pub root: PathBuf,
    pub is_git_repo: bool,
}

/// Resolves `project_root` (or current working directory) to the nearest `.git` root,
/// hard-refusing `$HOME` and filesystem roots unless `allow_home_root == true`.
///
/// When `require_git == false` and no `.git` ancestor exists, falls back to the
/// validated directory itself (supporting pre-`git init` greenfield repositories).
pub fn resolve_project_root(
    project_root: Option<&Path>,
    allow_home_root: bool,
    require_git: bool,
) -> Result<ResolvedRoot, String> {
    let candidate = match project_root {
        Some(p) => p.to_path_buf(),
        None => env::current_dir().map_err(|e| format!("failed to read cwd: {e}"))?,
    };
    validate_root_path(&candidate, allow_home_root).map_err(|e| e.to_string())?;
    match discover_git_root(&candidate, allow_home_root) {
        Ok(git_root) => Ok(ResolvedRoot {
            root: git_root,
            is_git_repo: true,
        }),
        Err(RootError::NotGitRepo(resolved)) if !require_git => {
            let clean =
                validate_root_path(&resolved, allow_home_root).map_err(|e| e.to_string())?;
            if !clean.is_dir() {
                return Err(format!(
                    "project root does not exist: '{}'",
                    clean.display()
                ));
            }
            Ok(ResolvedRoot {
                root: clean,
                is_git_repo: false,
            })
        }
        Err(err) => Err(err.to_string()),
    }
}

/// Repository ecosystems and shader/engine flags derived from working-tree files.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RepoEcosystems {
    pub ecosystems: Vec<EcosystemKind>,
    pub has_c_cpp: bool,
    pub has_hlsl_or_glsl: bool,
    pub has_wgsl_or_wesl: bool,
    pub has_godot: bool,
    pub file_count: usize,
    pub skipped_file_count: usize,
    pub skipped_entries: Vec<String>,
    pub symlink_escapes: Vec<String>,
}

impl RepoEcosystems {
    /// Detects active ecosystems inside `resolved` using Law G4 `velum::git_union`
    /// (falling back to a bounded non-symlink walk only when not a git repo or
    /// when `git` is unavailable; corrupt `.git/index` and git errors fail closed).
    pub fn detect(resolved: &ResolvedRoot, allow_home_root: bool) -> Result<Self, String> {
        let (mut files, mut skipped_entries, mut symlink_escapes) = if resolved.is_git_repo {
            match GitExec::collect_git_union(&resolved.root, allow_home_root) {
                Ok(res) => {
                    let mut files = res.files;
                    let mut skipped = res.skipped_entries;
                    let mut escapes = res.symlink_escapes;
                    reconcile_staged_symlinks(
                        &res.repo_root,
                        &mut files,
                        &mut skipped,
                        &mut escapes,
                    )?;
                    (files, skipped, escapes)
                }
                Err(GitUnionError::SpawnFailed { .. }) => walk_files_fallback(&resolved.root),
                Err(err) => return Err(err.to_string()),
            }
        } else {
            walk_files_fallback(&resolved.root)
        };
        files.sort();
        skipped_entries.sort();
        symlink_escapes.sort();
        let mut out = Self::from_paths(&files);
        out.skipped_file_count = skipped_entries.len();
        out.skipped_entries = skipped_entries;
        out.symlink_escapes = symlink_escapes;
        Ok(out)
    }

    /// Classifies a forward-slash-normalised relative file list across all 10 ecosystems.
    pub fn from_paths(files: &[String]) -> Self {
        let mut set = BTreeSet::new();
        let mut out = RepoEcosystems {
            file_count: files.len(),
            ..RepoEcosystems::default()
        };
        for rel in files {
            let base = rel.rsplit('/').next().unwrap_or(rel);
            let base_lc = base.to_ascii_lowercase();
            let ext_lc = base
                .rsplit_once('.')
                .map(|(_, e)| e.to_ascii_lowercase())
                .unwrap_or_default();

            if base == "Cargo.toml" {
                set.insert(EcosystemKind::Rust);
            }
            if base == "CMakeLists.txt" {
                set.insert(EcosystemKind::Cpp);
                out.has_c_cpp = true;
            }
            if matches!(
                ext_lc.as_str(),
                "c" | "cc" | "cpp" | "cxx" | "h" | "hh" | "hpp" | "hxx" | "inl"
            ) {
                out.has_c_cpp = true;
            }
            if base == "go.mod" {
                set.insert(EcosystemKind::Go);
            }
            if matches!(ext_lc.as_str(), "csproj" | "sln") {
                set.insert(EcosystemKind::Dotnet);
            }
            if base == "pyproject.toml" {
                set.insert(EcosystemKind::Python);
            }
            if base == "composer.json" {
                set.insert(EcosystemKind::Php);
            }
            if base == "package.json" {
                set.insert(EcosystemKind::Node);
            }
            if base_lc == "dockerfile" || ext_lc == "dockerfile" {
                set.insert(EcosystemKind::Containers);
            }
            if matches!(ext_lc.as_str(), "wgsl" | "wesl") {
                set.insert(EcosystemKind::Shaders);
                out.has_wgsl_or_wesl = true;
            }
            if matches!(ext_lc.as_str(), "hlsl" | "glsl" | "vert" | "frag" | "comp") {
                set.insert(EcosystemKind::Shaders);
                out.has_hlsl_or_glsl = true;
            }
            if base_lc == "project.godot" || matches!(ext_lc.as_str(), "gd" | "gdshader") {
                out.has_godot = true;
            }
            if ext_lc == "tf" {
                set.insert(EcosystemKind::Terraform);
            }
        }
        out.ecosystems = set.into_iter().collect();
        out
    }
}

fn run_git_ro(repo_root: &Path, args: &[&str]) -> Result<Vec<u8>, String> {
    let out = GitExec::run_output(repo_root, args)?;
    if !out.status.success() {
        return Err(format!(
            "git {} exited {}: {}",
            args.join(" "),
            out.status.code().unwrap_or(-1),
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(out.stdout)
}

/// Inspects staged git `120000` symlink entries (catching Windows `core.symlinks=false`
/// stub files and index-only symlinks) so they are excluded from manifests and recorded.
fn reconcile_staged_symlinks(
    canon_root: &Path,
    files: &mut Vec<String>,
    skipped_entries: &mut Vec<String>,
    symlink_escapes: &mut Vec<String>,
) -> Result<(), String> {
    let stage_z = run_git_ro(
        canon_root,
        &["--no-optional-locks", "ls-files", "--stage", "-z"],
    )?;
    for rec in stage_z.split(|&b| b == 0).filter(|r| !r.is_empty()) {
        let Some(tab) = rec.iter().position(|&b| b == b'\t') else {
            continue;
        };
        let meta = &rec[..tab];
        if !meta.starts_with(b"120000 ") {
            continue;
        }
        let oid = meta
            .split(|&b| b == b' ')
            .nth(1)
            .and_then(|b| std::str::from_utf8(b).ok());
        let rel = match std::str::from_utf8(&rec[tab + 1..]) {
            Ok(s) => normalize_rel_path(s),
            Err(_) => String::from_utf8_lossy(&rec[tab + 1..]).into_owned(),
        };
        if rel.is_empty() {
            continue;
        }
        files.retain(|f| f != &rel);
        let prefix = format!("{rel} (");
        if skipped_entries
            .iter()
            .any(|s| s == &rel || s.starts_with(&prefix))
        {
            continue;
        }
        if staged_symlink_escapes(canon_root, &rel, oid) {
            if !symlink_escapes.iter().any(|s| s == &rel) {
                symlink_escapes.push(rel.clone());
            }
            skipped_entries.push(format!("{rel} (staged_symlink_escape)"));
        } else {
            skipped_entries.push(format!("{rel} (staged_symlink)"));
        }
    }
    Ok(())
}

fn staged_symlink_escapes(canon_root: &Path, rel: &str, oid: Option<&str>) -> bool {
    let Some(oid) = oid else {
        return true;
    };
    let Ok(raw) = run_git_ro(canon_root, &["--no-optional-locks", "cat-file", "-p", oid]) else {
        return true;
    };
    let Ok(target_raw) = std::str::from_utf8(&raw) else {
        return true;
    };
    let target = target_raw.trim_end_matches(['\r', '\n']);
    if target.is_empty()
        || target.contains('\0')
        || target.starts_with('/')
        || target.starts_with('\\')
        || has_windows_device_prefix(target)
        || Path::new(target).is_absolute()
    {
        return true;
    }
    let mut parts: Vec<String> = rel
        .rsplit_once('/')
        .map(|(dir, _)| {
            dir.split('/')
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    for seg in target.replace('\\', "/").split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                if parts.pop().is_none() {
                    return true;
                }
            }
            normal => parts.push(normal.to_string()),
        }
    }
    let mut resolved = canon_root.to_path_buf();
    for seg in &parts {
        resolved.push(seg);
    }
    match fs::canonicalize(&resolved) {
        Ok(canon) => !is_within_root(&strip_verbatim_prefix(&canon), canon_root),
        Err(_) => true,
    }
}

fn is_reparse_dir(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        meta.file_type().is_dir() && (meta.file_attributes() & 0x0400) != 0
    }
    #[cfg(not(windows))]
    {
        let _ = meta;
        false
    }
}

fn walk_files_fallback(root: &Path) -> (Vec<String>, Vec<String>, Vec<String>) {
    let mut files = Vec::new();
    let mut skipped = Vec::new();
    let mut escapes = Vec::new();
    let mut stack = vec![(root.to_path_buf(), 0usize)];
    let canon_root = fs::canonicalize(root)
        .map(|p| strip_verbatim_prefix(&p))
        .unwrap_or_else(|_| root.to_path_buf());
    while let Some((dir, depth)) = stack.pop() {
        if depth > WALK_MAX_DEPTH || files.len() >= WALK_MAX_FILES {
            continue;
        }
        let Ok(rd) = fs::read_dir(&dir) else {
            continue;
        };
        for ent in rd.flatten() {
            let path = ent.path();
            let Ok(meta) = fs::symlink_metadata(&path) else {
                continue;
            };
            let rel = path
                .strip_prefix(&canon_root)
                .or_else(|_| path.strip_prefix(root))
                .ok()
                .map(normalize_separators);
            if meta.file_type().is_symlink() || is_reparse_dir(&meta) {
                if let Some(rel_s) = rel {
                    match fs::canonicalize(&path) {
                        Ok(t) if is_within_root(&strip_verbatim_prefix(&t), &canon_root) => {
                            skipped.push(format!("{rel_s} (in_repo_symlink)"));
                        }
                        _ => {
                            escapes.push(rel_s.clone());
                            skipped.push(rel_s);
                        }
                    }
                }
                continue;
            }
            let name = ent.file_name().to_string_lossy().into_owned();
            if meta.is_dir() {
                if !matches!(
                    name.as_str(),
                    ".git" | "target" | "node_modules" | ".fabrica" | "vendor"
                ) && !path.join(".git").exists()
                {
                    stack.push((path, depth + 1));
                }
            } else if meta.is_file() {
                if let Some(rel_s) = rel {
                    files.push(rel_s);
                }
            }
        }
    }
    files.sort();
    skipped.sort();
    escapes.sort();
    (files, skipped, escapes)
}
