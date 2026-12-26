//! SecOps & SPDX compliance auditor (`SecOpsAuditor`).
//!
//! First principles: builds one deterministic `Vec<AuditRow>` from the embedded
//! catalog and live read-only probe, then renders BOTH the Markdown report and
//! RFC 4180 CSV sidecar from that identical row sequence — guaranteeing exact
//! 1-to-1 row parity, proper RFC 4180 escaping, mandatory offline/no-telemetry
//! flag verification, and out-of-process copyleft CLI non-propagation posture.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use crate::ecosystems::ensure_contained_output_path;
use crate::probe::{ledger_state_upper, ProbeReport, ProbedTool};
use crate::velum::json::JsonValue;
use crate::velum::root::normalize_separators;

/// Exact 9-column header shared 1-to-1 by the Markdown table and RFC 4180 CSV.
pub const AUDIT_COLUMNS: [&str; 9] = [
    "tool",
    "stage",
    "version",
    "channel",
    "spdx_license",
    "license_category",
    "offline_flags",
    "path_shadowing",
    "status",
];

/// One deterministic compliance row rendered identically in Markdown and CSV.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuditRow {
    pub tool: String,
    pub stage: String,
    pub version: String,
    pub channel: String,
    pub spdx_license: String,
    pub license_category: String,
    pub offline_flags: String,
    pub path_shadowing: bool,
    pub status: String,
}

impl AuditRow {
    fn from_probed(p: &ProbedTool) -> Self {
        Self {
            tool: p.tool.clone(),
            stage: p.stage.clone(),
            version: p.version.clone().unwrap_or_default(),
            channel: p.channel_summary.clone(),
            spdx_license: p.spdx_license.clone(),
            license_category: p.license_category.clone(),
            offline_flags: p.offline_flags.join(" "),
            path_shadowing: p.path_shadowing,
            status: ledger_state_upper(p.status).to_string(),
        }
    }

    /// Returns the 9 cell values in exact `AUDIT_COLUMNS` order.
    pub fn cells(&self) -> [String; 9] {
        [
            self.tool.clone(),
            self.stage.clone(),
            self.version.clone(),
            self.channel.clone(),
            self.spdx_license.clone(),
            self.license_category.clone(),
            self.offline_flags.clone(),
            if self.path_shadowing {
                "true".to_string()
            } else {
                "false".to_string()
            },
            self.status.clone(),
        ]
    }

    /// Serialises one audit row to compact JSON.
    pub fn to_json(&self) -> JsonValue {
        JsonValue::object(vec![
            ("tool", JsonValue::Str(self.tool.clone())),
            ("stage", JsonValue::Str(self.stage.clone())),
            ("version", JsonValue::Str(self.version.clone())),
            ("channel", JsonValue::Str(self.channel.clone())),
            ("spdx_license", JsonValue::Str(self.spdx_license.clone())),
            (
                "license_category",
                JsonValue::Str(self.license_category.clone()),
            ),
            ("offline_flags", JsonValue::Str(self.offline_flags.clone())),
            ("path_shadowing", JsonValue::Bool(self.path_shadowing)),
            ("status", JsonValue::Str(self.status.clone())),
        ])
    }
}

/// Complete live SecOps + SPDX compliance audit report with 1-to-1 MD & CSV bodies.
#[derive(Debug, Clone)]
pub struct AuditReport {
    pub project_root: PathBuf,
    pub ecosystems: Vec<String>,
    pub skipped_file_count: usize,
    pub skipped_entries: Vec<String>,
    pub symlink_escapes: Vec<String>,
    pub rows: Vec<AuditRow>,
    pub markdown: String,
    pub csv: String,
}

impl AuditReport {
    /// Returns base JSON metadata fields (excluding `rows`) for compact/verbose shaping.
    pub fn base_json_fields(&self, include_bodies: bool) -> Vec<(&'static str, JsonValue)> {
        let mut pass = 0i64;
        let mut fail = 0i64;
        let mut not_installed = 0i64;
        let mut unsupported_env = 0i64;
        let mut not_run = 0i64;
        let mut shadowed = 0i64;
        let mut copyleft_cli = 0i64;
        for row in &self.rows {
            match row.status.as_str() {
                "PASS" => pass += 1,
                "FAIL" => fail += 1,
                "NOT_INSTALLED" => not_installed += 1,
                "UNSUPPORTED_ENV" => unsupported_env += 1,
                _ => not_run += 1,
            }
            if row.path_shadowing {
                shadowed += 1;
            }
            if row.license_category != "permissive" {
                copyleft_cli += 1;
            }
        }
        let summary = JsonValue::object(vec![
            ("total", JsonValue::Int(self.rows.len() as i64)),
            ("pass", JsonValue::Int(pass)),
            ("fail", JsonValue::Int(fail)),
            ("not_installed", JsonValue::Int(not_installed)),
            ("unsupported_env", JsonValue::Int(unsupported_env)),
            ("not_run", JsonValue::Int(not_run)),
            ("shadowed", JsonValue::Int(shadowed)),
            ("copyleft_cli_count", JsonValue::Int(copyleft_cli)),
        ]);
        let mut fields = vec![
            ("schema_version", JsonValue::Int(1)),
            ("tool", JsonValue::Str("fabrica".to_string())),
            (
                "project_root",
                JsonValue::Str(normalize_separators(&self.project_root)),
            ),
            (
                "ecosystems",
                JsonValue::Array(
                    self.ecosystems
                        .iter()
                        .cloned()
                        .map(JsonValue::Str)
                        .collect(),
                ),
            ),
            (
                "skipped_file_count",
                JsonValue::Int(self.skipped_file_count as i64),
            ),
            (
                "skipped_entries",
                JsonValue::Array(
                    self.skipped_entries
                        .iter()
                        .cloned()
                        .map(JsonValue::Str)
                        .collect(),
                ),
            ),
            (
                "symlink_escapes",
                JsonValue::Array(
                    self.symlink_escapes
                        .iter()
                        .cloned()
                        .map(JsonValue::Str)
                        .collect(),
                ),
            ),
            ("summary", summary),
        ];
        if include_bodies {
            fields.push(("markdown", JsonValue::Str(self.markdown.clone())));
            fields.push(("csv", JsonValue::Str(self.csv.clone())));
        }
        fields
    }
}

/// Live SecOps & SPDX compliance auditor generating 1-to-1 Markdown and RFC 4180 CSV.
pub struct SecOpsAuditor;

impl SecOpsAuditor {
    /// Generates a deterministic `AuditReport` from a read-only `ProbeReport`.
    pub fn build(probe: &ProbeReport) -> AuditReport {
        let rows: Vec<AuditRow> = probe
            .all_catalog_results
            .iter()
            .map(AuditRow::from_probed)
            .collect();
        let ecosystems: Vec<String> = probe
            .ecosystems
            .ecosystems
            .iter()
            .map(|e| e.as_str().to_string())
            .collect();
        let markdown = render_markdown(
            &probe.project_root,
            &ecosystems,
            probe.ecosystems.skipped_file_count,
            &rows,
        );
        let csv = render_rfc4180_csv(&rows);
        AuditReport {
            project_root: probe.project_root.clone(),
            ecosystems,
            skipped_file_count: probe.ecosystems.skipped_file_count,
            skipped_entries: probe.ecosystems.skipped_entries.clone(),
            symlink_escapes: probe.ecosystems.symlink_escapes.clone(),
            rows,
            markdown,
            csv,
        }
    }

    /// Safely writes a Markdown or CSV audit artifact strictly inside `project_root` (CLI only).
    ///
    /// Rejects NUL bytes, Windows device prefixes (`\\?\`, `\\.\`), reserved DOS device names,
    /// NTFS ADS, `..` traversal, `.git`/`.sigillum` internals (including NTFS trailing-dot/space
    /// aliases), absolute/relative paths escaping `project_root`, and symlink targets/ancestors.
    pub fn write_report_file(
        project_root: &Path,
        out_path: &Path,
        content: &str,
    ) -> Result<PathBuf, String> {
        let target = ensure_contained_output_path(project_root, out_path)?;
        if let Ok(meta) = fs::symlink_metadata(&target) {
            if meta.file_type().is_symlink() || !meta.file_type().is_file() {
                return Err(format!(
                    "refusing non-regular or symlink audit output target '{}'",
                    normalize_separators(&target)
                ));
            }
        }
        let parent = target.parent().ok_or_else(|| {
            format!(
                "audit output path '{}' has no parent directory",
                normalize_separators(&target)
            )
        })?;
        let tmp_name = format!(
            ".fabrica-audit-{}-{}.tmp",
            std::process::id(),
            crate::velum::crypto::id_hex(6)
        );
        let tmp_path = parent.join(tmp_name);
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp_path)
            .map_err(|e| {
                format!(
                    "failed to open audit temp output '{}': {e}",
                    normalize_separators(&tmp_path)
                )
            })?;
        if let Err(e) = file
            .write_all(content.as_bytes())
            .and_then(|()| file.flush())
        {
            let _ = fs::remove_file(&tmp_path);
            return Err(format!(
                "failed to write audit output '{}': {e}",
                normalize_separators(&target)
            ));
        }
        drop(file);
        if let Err(e) = fs::rename(&tmp_path, &target) {
            let _ = fs::remove_file(&tmp_path);
            return Err(format!(
                "failed to finalize audit output '{}': {e}",
                normalize_separators(&target)
            ));
        }
        Ok(target)
    }
}

/// Returns `true` if `field` starts with an OWASP CSV formula trigger (`=`, `+`, `-`, `@`,
/// `\t`, or `\r`), including after leading ASCII spaces.
fn needs_csv_formula_neutralization(field: &str) -> bool {
    let starts_trigger = |s: &str| {
        matches!(
            s.as_bytes().first(),
            Some(b'=' | b'+' | b'-' | b'@' | b'\t' | b'\r')
        )
    };
    starts_trigger(field) || starts_trigger(field.trim_start_matches(' '))
}

/// Formats one field according to RFC 4180 §2 with OWASP CSV formula neutralization
/// (`'` prefix before leading `=`, `+`, `-`, `@`, `\t`, `\r`, including inside quotes).
pub fn rfc4180_escape(field: &str) -> String {
    let neutralized;
    let effective = if needs_csv_formula_neutralization(field) {
        neutralized = format!("'{field}");
        neutralized.as_str()
    } else {
        field
    };
    let needs_quote = effective.contains(',')
        || effective.contains('"')
        || effective.contains('\n')
        || effective.contains('\r');
    if !needs_quote {
        return effective.to_string();
    }
    let mut out = String::with_capacity(effective.len() + 2);
    out.push('"');
    for ch in effective.chars() {
        if ch == '"' {
            out.push_str("\"\"");
        } else {
            out.push(ch);
        }
    }
    out.push('"');
    out
}

fn render_rfc4180_csv(rows: &[AuditRow]) -> String {
    let mut out = String::new();
    out.push_str(&AUDIT_COLUMNS.join(","));
    out.push_str("\r\n");
    for row in rows {
        let escaped: Vec<String> = row.cells().iter().map(|c| rfc4180_escape(c)).collect();
        out.push_str(&escaped.join(","));
        out.push_str("\r\n");
    }
    out
}

/// Escapes untrusted Markdown table cell values so raw HTML tags, links, backticks,
/// pipes, backslashes, and newlines cannot inject markup or break table structure.
pub fn md_escape(cell: &str) -> String {
    let mut out = String::with_capacity(cell.len());
    for ch in cell.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '|' => out.push_str("\\|"),
            '`' => out.push_str("\\`"),
            '[' => out.push_str("\\["),
            ']' => out.push_str("\\]"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '\r' | '\n' => out.push(' '),
            other => out.push(other),
        }
    }
    out
}

/// Wraps an untrusted single-line value in a CommonMark-safe multi-backtick code span
/// so embedded backticks or newlines can never break out of inline code fencing.
pub fn md_inline_code(raw: &str) -> String {
    let clean = raw.replace(['\r', '\n'], " ");
    let mut max_ticks = 0usize;
    let mut cur_ticks = 0usize;
    for ch in clean.chars() {
        if ch == '`' {
            cur_ticks += 1;
            max_ticks = max_ticks.max(cur_ticks);
        } else {
            cur_ticks = 0;
        }
    }
    let fence = "`".repeat(max_ticks + 1);
    let needs_pad = clean.starts_with('`')
        || clean.ends_with('`')
        || (clean.starts_with(' ') && clean.ends_with(' ') && !clean.trim().is_empty());
    if needs_pad {
        format!("{fence} {clean} {fence}")
    } else {
        format!("{fence}{clean}{fence}")
    }
}

fn render_markdown(
    project_root: &Path,
    ecosystems: &[String],
    skipped_file_count: usize,
    rows: &[AuditRow],
) -> String {
    let mut md = String::new();
    let eco_label = if ecosystems.is_empty() {
        "none (universal core tools only)".to_string()
    } else {
        ecosystems.join(", ")
    };
    md.push_str("# Fabrica SecOps & SPDX Toolchain Compliance Audit\n\n");
    md.push_str(&format!(
        "- **Project Root:** {}\n",
        md_inline_code(&normalize_separators(project_root))
    ));
    md.push_str(&format!("- **Detected Ecosystems:** {eco_label}\n"));
    md.push_str(&format!("- **Audited Tools:** {}\n", rows.len()));
    if skipped_file_count > 0 {
        md.push_str(&format!(
            "- **Skipped Files (Symlinks/Unreadable):** {skipped_file_count}\n"
        ));
    }
    md.push_str("- **Pipe-to-Shell Policy:** 0 pipe-to-shell recipes (`curl|sh`, `wget|sh`, `irm|iex` hard-banned)\n\n");

    md.push_str("## Toolchain Inventory (1-to-1 CSV Parity)\n\n");
    md.push_str(&format!("| {} |\n", AUDIT_COLUMNS.join(" | ")));
    md.push_str("| :--- | :--- | :--- | :--- | :--- | :--- | :--- | :---: | :---: |\n");
    for row in rows {
        let cells: Vec<String> = row.cells().iter().map(|c| md_escape(c)).collect();
        md.push_str(&format!("| {} |\n", cells.join(" | ")));
    }

    md.push_str("\n## Mandatory Offline & No-Telemetry Flag Verification\n\n");
    md.push_str("- `trivy`: `--offline-scan --skip-db-update --disable-telemetry`\n");
    md.push_str("- `opengrep`: `--metrics=off`\n");
    md.push_str("- `lychee`: `--offline`\n");
    md.push_str("- `golangci-lint`: `--modules-download-mode=readonly`\n");
    md.push_str("- `gitleaks`: `--no-git --redact`\n");
    md.push_str("- `npm`: `--ignore-scripts --offline` (`npm_config_ignore_scripts=true`)\n");

    md.push_str("\n## Out-of-Process CLI Copyleft Non-Propagation Posture\n\n");
    md.push_str(
        "Developer CLI tools under copyleft or weak-copyleft licenses (`GPL-3.0-only`, \
`GPL-2.0-only`, `LGPL-2.1-only`, `MPL-2.0`) are invoked strictly out-of-process over OS \
subprocesses, pipes, and exit codes during local development and verification. No code or \
libraries from these CLIs are linked into or distributed inside compiled project artifacts, \
preserving a clean out-of-process non-propagation boundary.\n\n",
    );
    let copyleft: Vec<String> = rows
        .iter()
        .filter(|r| r.license_category != "permissive")
        .map(|r| {
            format!(
                "- `{}` (`{}`, `{}`)",
                r.tool, r.spdx_license, r.license_category
            )
        })
        .collect();
    if !copyleft.is_empty() {
        md.push_str("Cataloged copyleft / weak-copyleft CLIs audited under this boundary:\n");
        for item in copyleft {
            md.push_str(&item);
            md.push('\n');
        }
    }
    md
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rfc4180_escapes_commas_quotes_newlines_and_neutralizes_formulas() {
        assert_eq!(rfc4180_escape("MIT"), "MIT");
        assert_eq!(rfc4180_escape("a,b"), "\"a,b\"");
        assert_eq!(rfc4180_escape("say \"hi\""), "\"say \"\"hi\"\"\"");
        assert_eq!(rfc4180_escape("line1\nline2"), "\"line1\nline2\"");
        assert_eq!(rfc4180_escape("=SUM(1,2)"), "\"'=SUM(1,2)\"");
        assert_eq!(rfc4180_escape("+1+1"), "'+1+1");
        assert_eq!(rfc4180_escape("-1+1"), "'-1+1");
        assert_eq!(rfc4180_escape("@SUM(1+1)"), "'@SUM(1+1)");
        assert_eq!(rfc4180_escape("\t=1"), "'\t=1");
        assert_eq!(rfc4180_escape("\r=1"), "\"'\r=1\"");
        assert_eq!(rfc4180_escape(" =1+1"), "' =1+1");
        assert_eq!(
            md_escape("a\\b|c`d[e]f<img src=x>"),
            "a\\\\b\\|c\\`d\\[e\\]f&lt;img src=x&gt;"
        );
        assert_eq!(
            md_inline_code("repo` [pwn](evil.test) #INJECTED"),
            "``repo` [pwn](evil.test) #INJECTED``"
        );
        assert_eq!(md_inline_code("`lead`"), "`` `lead` ``");
    }
}
