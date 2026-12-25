use std::fs;
use std::path::Path;

use fabrica::velum::toml::{parse as parse_toml, TomlValue};

#[test]
fn cargo_toml_has_zero_dependencies() {
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let cargo_toml_raw =
        fs::read_to_string(manifest_dir.join("Cargo.toml")).expect("read Cargo.toml");

    for (idx, line) in cargo_toml_raw.lines().enumerate() {
        let trimmed = line.trim();
        if trimmed.starts_with('#') {
            continue;
        }
        assert!(
            !trimmed.starts_with("[target.") && !trimmed.starts_with("[target]"),
            "Cargo.toml line {} must not declare target-specific sections: {}",
            idx + 1,
            trimmed
        );
    }

    let parsed = parse_toml(&cargo_toml_raw).expect("parse Cargo.toml with velum::toml");
    for section in ["dependencies", "dev-dependencies", "build-dependencies"] {
        if let Some(val) = parsed.get(section) {
            let tbl = val
                .as_table()
                .unwrap_or_else(|| panic!("[{section}] must be a table"));
            assert!(
                tbl.is_empty(),
                "[{section}] must be completely empty, found: {tbl:?}"
            );
        }
    }
    assert!(
        parsed.get("target").is_none(),
        "Cargo.toml must not have any [target.*] entries"
    );
}

#[test]
fn cargo_lock_has_exactly_one_package() {
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let lock_raw =
        fs::read_to_string(manifest_dir.join("Cargo.lock")).expect("Cargo.lock must exist");

    let raw_pkg_headers = lock_raw
        .lines()
        .filter(|l| l.trim() == "[[package]]")
        .count();
    assert_eq!(
        raw_pkg_headers, 1,
        "Cargo.lock must contain strictly 1 [[package]] entry, found {raw_pkg_headers}"
    );

    let parsed = parse_toml(&lock_raw).expect("parse Cargo.lock with velum::toml");
    let pkgs = parsed
        .get("package")
        .and_then(TomlValue::as_array)
        .expect("Cargo.lock must contain [[package]] array");
    assert_eq!(pkgs.len(), 1);
    assert_eq!(
        pkgs[0].get("name").and_then(TomlValue::as_str),
        Some("fabrica")
    );
}

#[test]
fn crate_forbids_unsafe_and_meets_modularity_limits() {
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    for root_file in ["src/lib.rs", "src/main.rs", "src/bin/fabrica-mcp.rs"] {
        let src = fs::read_to_string(manifest_dir.join(root_file))
            .unwrap_or_else(|e| panic!("read {root_file}: {e}"));
        assert!(
            src.contains("#![forbid(unsafe_code)]"),
            "{root_file} must declare #![forbid(unsafe_code)]"
        );
    }

    let mut stack = vec![manifest_dir.join("src")];
    while let Some(dir) = stack.pop() {
        for ent in fs::read_dir(&dir).expect("read src dir").flatten() {
            let path = ent.path();
            if path.is_dir() {
                if path.file_name().and_then(|s| s.to_str()) == Some("velum") {
                    continue;
                }
                stack.push(path);
                continue;
            }
            if path.extension().and_then(|s| s.to_str()) != Some("rs") {
                continue;
            }
            let src = fs::read_to_string(&path).expect("read source file");
            let exec_loc = src
                .lines()
                .filter(|l| {
                    let t = l.trim();
                    !t.is_empty() && !t.starts_with("//")
                })
                .count();
            assert!(
                exec_loc < 500,
                "{} has {} executable LOC (must be < 500)",
                path.display(),
                exec_loc
            );
            assert!(
                !src.contains("// TODO"),
                "{} contains unresolved TODO marker",
                path.display()
            );
        }
    }
}
