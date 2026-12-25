use std::fs;
use std::path::PathBuf;

use fabrica::baseline::{BaselineManager, BaselineMode};
use fabrica::ecosystems::resolve_project_root;
use fabrica::velum::crypto::{id_hex, sha256_hex};

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(prefix: &str) -> Self {
        let path = std::env::temp_dir().join(format!("fabrica_base_{prefix}_{}", id_hex(8)));
        fs::create_dir_all(&path).expect("create temp dir");
        Self { path }
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

#[test]
fn brownfield_configs_are_never_clobbered_and_greenfield_missing_files_are_created() {
    let tmp = TempDir::new("brownfield");
    let repo = tmp.path.join("repo");
    fs::create_dir_all(&repo).unwrap();
    fs::write(repo.join("CMakeLists.txt"), "project(legacy_cpp)\n").unwrap();
    fs::write(repo.join("Legacy.csproj"), "<Project />\n").unwrap();
    fs::write(repo.join("Cargo.toml"), "[package]\nname=\"hybrid\"\n").unwrap();

    // Existing brownfield files with custom content that MUST survive untouched.
    let existing_cf = b"BasedOnStyle: Google\nIndentWidth: 2\n# custom legacy style\n";
    let existing_props =
        b"<Project><PropertyGroup><LangVersion>10</LangVersion></PropertyGroup></Project>\n";
    fs::write(repo.join(".clang-format"), existing_cf).unwrap();
    fs::write(repo.join("Directory.Build.props"), existing_props).unwrap();
    let expected_cf_sha = sha256_hex(existing_cf);
    let expected_props_sha = sha256_hex(existing_props);

    let resolved = resolve_project_root(Some(&repo), false, false).expect("resolve root");

    // 1. `--check` mode writes zero files.
    let check_report = BaselineManager::new()
        .run(&resolved, false, BaselineMode::Check)
        .expect("baseline check");
    assert!(!repo.join(".clang-tidy").exists());
    assert!(!repo.join("tools/ast-grep/sgconfig.yml").exists());
    assert!(check_report.brownfield_guidance.is_some());

    // 2. `--apply-missing` creates missing greenfield files atomically via create_new(true)
    //    and leaves existing brownfield configs byte-for-byte identical.
    let apply_report = BaselineManager::new()
        .run(&resolved, false, BaselineMode::ApplyMissing)
        .expect("baseline apply");

    let after_cf = fs::read(repo.join(".clang-format")).unwrap();
    let after_props = fs::read(repo.join("Directory.Build.props")).unwrap();
    assert_eq!(
        sha256_hex(&after_cf),
        expected_cf_sha,
        "existing .clang-format SHA-256 MUST be unchanged"
    );
    assert_eq!(
        sha256_hex(&after_props),
        expected_props_sha,
        "existing Directory.Build.props SHA-256 MUST be unchanged"
    );

    let cf_rec = apply_report
        .files
        .iter()
        .find(|f| f.path == ".clang-format")
        .unwrap();
    assert_eq!(cf_rec.status, "preserved_brownfield");
    assert_eq!(
        cf_rec.sha256.as_deref(),
        Some(format!("sha256:{expected_cf_sha}").as_str())
    );

    let props_rec = apply_report
        .files
        .iter()
        .find(|f| f.path == "Directory.Build.props")
        .unwrap();
    assert_eq!(props_rec.status, "preserved_brownfield");

    // Missing greenfield assets were created atomically.
    for created in [
        ".clang-tidy",
        "cmake/SanitizerAllocatorGuard.cmake",
        "tools/fabrica/allocator_guard.rs.template",
        "tools/ast-grep/sgconfig.yml",
        "tools/ast-grep/rules/no-suppression-smuggling.yml",
        "tools/ast-grep/rules/no-pipe-to-shell.yml",
    ] {
        assert!(
            repo.join(created).is_file(),
            "missing greenfield baseline '{created}' should be created"
        );
        let rec = apply_report
            .files
            .iter()
            .find(|f| f.path == created)
            .unwrap();
        assert_eq!(rec.status, "created_greenfield");
    }

    // Verify allocator guard content carries !ENABLE_SANITIZERS / not(miri) semantics.
    let cmake_guard = fs::read_to_string(repo.join("cmake/SanitizerAllocatorGuard.cmake")).unwrap();
    assert!(cmake_guard.contains("ENABLE_SANITIZERS"));
    let rs_guard =
        fs::read_to_string(repo.join("tools/fabrica/allocator_guard.rs.template")).unwrap();
    assert!(rs_guard.contains("not(miri)"));
}

#[test]
fn clang_format_is_strictly_fenced_away_from_wgsl_wesl_and_godot_repos() {
    // Case A: WGSL-only shader repo (Rust + wgpu).
    let wgsl_tmp = TempDir::new("wgsl");
    let wgsl_repo = wgsl_tmp.path.join("repo");
    fs::create_dir_all(&wgsl_repo).unwrap();
    fs::write(wgsl_repo.join("Cargo.toml"), "[package]\nname=\"gpu\"\n").unwrap();
    fs::write(wgsl_repo.join("shader.wgsl"), "@compute fn main() {}\n").unwrap();
    let res = resolve_project_root(Some(&wgsl_repo), false, false).unwrap();
    let rep = BaselineManager::new()
        .run(&res, false, BaselineMode::ApplyMissing)
        .unwrap();
    assert!(
        !wgsl_repo.join(".clang-format").exists(),
        ".clang-format MUST NOT be created for WGSL repos"
    );
    assert!(rep
        .files
        .iter()
        .any(|f| f.path == ".clang-format" && f.status == "fenced_excluded"));

    // Case B: Godot repo (even if C++/GLSL files exist).
    let godot_tmp = TempDir::new("godot");
    let godot_repo = godot_tmp.path.join("repo");
    fs::create_dir_all(&godot_repo).unwrap();
    fs::write(godot_repo.join("project.godot"), "[application]\n").unwrap();
    fs::write(godot_repo.join("fx.glsl"), "void main() {}\n").unwrap();
    fs::write(godot_repo.join("CMakeLists.txt"), "project(gdext)\n").unwrap();
    let res_g = resolve_project_root(Some(&godot_repo), false, false).unwrap();
    let rep_g = BaselineManager::new()
        .run(&res_g, false, BaselineMode::ApplyMissing)
        .unwrap();
    assert!(
        !godot_repo.join(".clang-format").exists(),
        ".clang-format MUST NOT be created for Godot repos"
    );
    assert!(rep_g
        .files
        .iter()
        .any(|f| f.path == ".clang-format" && f.status == "fenced_excluded"));

    // Case C: Pure HLSL/GLSL repo (no WGSL/Godot) -> `.clang-format` IS created.
    let hlsl_tmp = TempDir::new("hlsl");
    let hlsl_repo = hlsl_tmp.path.join("repo");
    fs::create_dir_all(&hlsl_repo).unwrap();
    fs::write(
        hlsl_repo.join("pass.hlsl"),
        "float4 main() : SV_Target { return 0; }\n",
    )
    .unwrap();
    let res_h = resolve_project_root(Some(&hlsl_repo), false, false).unwrap();
    let _ = BaselineManager::new()
        .run(&res_h, false, BaselineMode::ApplyMissing)
        .unwrap();
    assert!(
        hlsl_repo.join(".clang-format").is_file(),
        ".clang-format should be created for pure HLSL repos"
    );
}

#[test]
fn refuses_parent_file_collision_and_symlinks() {
    let tmp = TempDir::new("collision");
    let repo = tmp.path.join("repo");
    fs::create_dir_all(&repo).unwrap();
    // Put a regular file at `tools` where directory `tools/ast-grep/` needs to live -> fail closed.
    fs::write(repo.join("tools"), "not a directory\n").unwrap();
    let res = resolve_project_root(Some(&repo), false, false).unwrap();
    let err = BaselineManager::new()
        .run(&res, false, BaselineMode::ApplyMissing)
        .unwrap_err();
    assert!(err.contains("not a directory"), "unexpected error: {err}");

    // On Unix (or privileged Windows), verify symlink target refusal.
    #[cfg(unix)]
    {
        let sym_tmp = TempDir::new("symlink");
        let sym_repo = sym_tmp.path.join("repo");
        fs::create_dir_all(&sym_repo).unwrap();
        fs::write(sym_repo.join("CMakeLists.txt"), "project(sym)\n").unwrap();
        let outside = sym_tmp.path.join("outside.txt");
        fs::write(&outside, "secret").unwrap();
        std::os::unix::fs::symlink(&outside, sym_repo.join(".clang-format")).unwrap();
        let res_s = resolve_project_root(Some(&sym_repo), false, false).unwrap();
        let err_s = BaselineManager::new()
            .run(&res_s, false, BaselineMode::ApplyMissing)
            .unwrap_err();
        assert!(
            err_s.contains("symlink"),
            "expected symlink refusal: {err_s}"
        );
    }
}

#[test]
fn concurrent_apply_missing_is_atomic_and_never_corrupts_brownfield_or_greenfield() {
    let tmp = TempDir::new("race");
    let repo = tmp.path.join("repo");
    fs::create_dir_all(&repo).unwrap();
    fs::write(repo.join("CMakeLists.txt"), "project(race)\n").unwrap();
    let original = b"BasedOnStyle: Mozilla\n";
    fs::write(repo.join(".clang-format"), original).unwrap();
    let orig_sha = sha256_hex(original);

    let mut handles = Vec::new();
    for _ in 0..4 {
        let r = repo.clone();
        handles.push(std::thread::spawn(move || {
            let res = resolve_project_root(Some(&r), false, false).unwrap();
            BaselineManager::new()
                .run(&res, false, BaselineMode::ApplyMissing)
                .unwrap()
        }));
    }
    for h in handles {
        let rep = h.join().expect("thread join");
        let cf = rep
            .files
            .iter()
            .find(|f| f.path == ".clang-format")
            .unwrap();
        assert_eq!(cf.status, "preserved_brownfield");
    }
    assert_eq!(
        sha256_hex(&fs::read(repo.join(".clang-format")).unwrap()),
        orig_sha
    );
    assert!(repo.join(".clang-tidy").is_file());
    assert!(repo.join("tools/ast-grep/sgconfig.yml").is_file());
}
