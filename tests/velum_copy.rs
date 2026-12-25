use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use fabrica::velum::crypto::sha256_hex;

/// Exact per-file LF-normalized SHA-256 stamps from Velum v0.3.6 (`conformance/core-stamps.txt`).
const VELUM_V036_STAMPS: &[(&str, &str)] = &[
    (
        "compact.rs",
        "f921bdfe8708f3e95f95b5a8bdba7826728ecf39a0a60de7ac1661aedf40e82e",
    ),
    (
        "crypto.rs",
        "2a776531d786a0f01cc657cc6020f3a1a9c5aa1c97a8e419c0086e1bf50cebfd",
    ),
    (
        "fence.rs",
        "9e4c2ab32c2667f655f986a4ed04cc69516010ecded46063db5dc40496082715",
    ),
    (
        "git_config.rs",
        "d89ff66a293a9e75d1485fb6e32b1f891cdcfdd15b2ac82d3b8eff980af3d832",
    ),
    (
        "git_union.rs",
        "134806e05a3d105bf2934534287b3716a843f15e3661c28800761711d62a6ae0",
    ),
    (
        "health.rs",
        "77e2f54b859266d7f2dec6a0576b89588ba65de3236a8052f1c736e8336158cf",
    ),
    (
        "json.rs",
        "4e130db194726393f9d8ff383b94ba596b7052b6535a1e75c4088bc22fd7c0be",
    ),
    (
        "json_parse.rs",
        "c514d82dc0007cb31761d68683a041f3c139bb2e2612b581a46e8d6a56d3e989",
    ),
    (
        "mcp.rs",
        "edf27dc8792d28e65390a7d0ae106caa66c6399cc6b53d558cece5b8628d77b0",
    ),
    (
        "mcp_dispatch.rs",
        "3c1a7d92ba5d5a87b291ce5d864b64ffc54f0732cd52f0295089310b2dfa0df6",
    ),
    (
        "os_tools.rs",
        "2c36b5c2de4167ea50912b65154d74ec8eb0e1c90dda782388fb7800e29f9da4",
    ),
    (
        "os_tools_resolve.rs",
        "12e28d3522c061fa0d64aa8473f1a86494cfb031bbb03a140e097baab824aa77",
    ),
    (
        "root.rs",
        "dfdad08d597fc9a9f80e6bab7831c61f90e4560ecbc3dee182372dff03dd8a7e",
    ),
    (
        "stamp.rs",
        "ba9ebcf492419381b73f6507bf029915f8c47984eaaf0e8bc5d28bfcd9b5ec65",
    ),
    (
        "toml.rs",
        "ee0c435522a519debf6f78700d4492c8ad5bc9259c27022f5e448d5dd744fc99",
    ),
    (
        "toml_parse.rs",
        "3e99822cd758634212080ef3071096595099fed1fb0d503c55d14ad71fd2e8e1",
    ),
    (
        "toml_scalar.rs",
        "62107291090e6d9d6584c9460ddceb5bd15b3ab8b25e0bfa08e9282ff94f39bd",
    ),
    (
        "unicode.rs",
        "d1898f8403b8d3fa9f1ea9cc049f61f86ee99dd29e8d52d1f62d1c5c5049e815",
    ),
    (
        "unicode_nfkc.rs",
        "bbbab19ecbabc908fa1a14d63a732968b9b41740872dec8015cdf70bf0330060",
    ),
    (
        "unicode_tables.rs",
        "77d6c0e0b3ec48f219a4e5c9398e09ee5c5d21e24052bc5adeafb2e722f3738e",
    ),
];

fn normalize_crlf(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\r' && i + 1 < bytes.len() && bytes[i + 1] == b'\n' {
            i += 1;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    out
}

#[test]
fn embedded_velum_v036_subset_matches_pinned_sha256_hashes() {
    let velum_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/velum");
    let mut disk_files: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    for ent in fs::read_dir(&velum_dir).expect("read src/velum").flatten() {
        let path = ent.path();
        if path.extension().and_then(|s| s.to_str()) == Some("rs") {
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            let raw = fs::read(&path).expect("read velum file");
            disk_files.insert(name, raw);
        }
    }

    assert_eq!(
        disk_files.len(),
        VELUM_V036_STAMPS.len() + 1,
        "expected exactly 21 files (20 Velum v0.3.6 leaves + mod.rs)"
    );
    assert!(
        disk_files.contains_key("mod.rs"),
        "src/velum/mod.rs must exist"
    );

    for (name, expected_hash) in VELUM_V036_STAMPS {
        let raw = disk_files
            .get(*name)
            .unwrap_or_else(|| panic!("missing embedded Velum v0.3.6 file src/velum/{name}"));
        let actual_hash = sha256_hex(&normalize_crlf(raw));
        assert_eq!(
            actual_hash, *expected_hash,
            "src/velum/{name} hash mismatch vs Velum v0.3.6 (never edit embedded Velum files)"
        );
    }

    let mod_src = std::str::from_utf8(&disk_files["mod.rs"]).expect("mod.rs utf-8");
    for (name, _) in VELUM_V036_STAMPS {
        let mod_name = name.trim_end_matches(".rs");
        assert!(
            mod_src.contains(&format!("pub mod {mod_name};")),
            "src/velum/mod.rs missing `pub mod {mod_name};`"
        );
    }
}
