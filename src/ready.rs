//! 5-state operational readiness probe (`ReadyProbe`).
//!
//! First principles: emits `velum::health::HealthState` (`UNINDEXED | INDEXING |
//! READY_EMPTY | READY | ERROR`) strictly distinct from `ToolLedgerState`
//! verification tokens (`PASS | FAIL | NOT_INSTALLED | UNSUPPORTED_ENV | NOT_RUN`).

use std::path::{Path, PathBuf};

use crate::catalog::ToolCatalog;
use crate::ecosystems::{resolve_project_root, RepoEcosystems};
use crate::velum::health::{HealthState, ReadyEnvelope};
use crate::velum::json::JsonValue;
use crate::velum::root::normalize_separators;

/// Structured readiness report emitted by `fabrica ready --json` and `fabrica_ready`.
#[derive(Debug, Clone)]
pub struct ReadyReport {
    pub project_root: PathBuf,
    pub envelope: ReadyEnvelope,
    pub ecosystems: Vec<String>,
    pub skipped_file_count: usize,
    pub skipped_entries: Vec<String>,
    pub symlink_escapes: Vec<String>,
}

impl ReadyReport {
    /// Serialises to the canonical readiness JSON envelope (`spec-project.md` §8.1)
    /// while preserving every standard `velum::health::ReadyEnvelope` field.
    pub fn to_json(&self) -> JsonValue {
        let mut obj = self.envelope.to_json();
        obj.set_key("schema_version", JsonValue::Int(1));
        obj.set_key(
            "project_root",
            JsonValue::Str(normalize_separators(&self.project_root)),
        );
        obj.set_key(
            "ecosystems",
            JsonValue::Array(
                self.ecosystems
                    .iter()
                    .cloned()
                    .map(JsonValue::Str)
                    .collect(),
            ),
        );
        obj.set_key(
            "skipped_file_count",
            JsonValue::Int(self.skipped_file_count as i64),
        );
        obj.set_key(
            "skipped_entries",
            JsonValue::Array(
                self.skipped_entries
                    .iter()
                    .cloned()
                    .map(JsonValue::Str)
                    .collect(),
            ),
        );
        obj.set_key(
            "symlink_escapes",
            JsonValue::Array(
                self.symlink_escapes
                    .iter()
                    .cloned()
                    .map(JsonValue::Str)
                    .collect(),
            ),
        );
        obj
    }
}

/// Evaluates embedded catalog integrity, `$HOME`/root guard, and repo ecosystem readiness.
pub struct ReadyProbe;

impl ReadyProbe {
    /// Checks readiness for `project_root` (defaulting to cwd), enforcing `$HOME` refusal.
    pub fn check(
        project_root: Option<&Path>,
        allow_home_root: bool,
    ) -> Result<ReadyReport, String> {
        let resolved = resolve_project_root(project_root, allow_home_root, false)?;
        let catalog = match ToolCatalog::load() {
            Ok(c) => c,
            Err(err) => {
                let env = ReadyEnvelope::new(
                    "fabrica",
                    env!("CARGO_PKG_VERSION"),
                    HealthState::Error,
                    format!("embedded catalog failed validation: {err}"),
                )
                .with_fix("rebuild fabrica from a verified clean checkout");
                return Ok(ReadyReport {
                    project_root: resolved.root,
                    envelope: env,
                    ecosystems: Vec::new(),
                    skipped_file_count: 0,
                    skipped_entries: Vec::new(),
                    symlink_escapes: Vec::new(),
                });
            }
        };

        let repo_ecos = RepoEcosystems::detect(&resolved, allow_home_root)?;
        let ecosystems: Vec<String> = repo_ecos
            .ecosystems
            .iter()
            .map(|e| e.as_str().to_string())
            .collect();

        let (health, summary) = if ecosystems.is_empty() {
            (
                HealthState::ReadyEmpty,
                format!(
                    "Embedded catalog loaded ({} tools); no language ecosystem manifests detected (universal SecOps tools available).",
                    catalog.tools().len()
                ),
            )
        } else {
            (
                HealthState::Ready,
                format!(
                    "Embedded catalog loaded ({} tools); detected {} ecosystems ({}).",
                    catalog.tools().len(),
                    ecosystems.len(),
                    ecosystems.join(", ")
                ),
            )
        };

        let envelope = ReadyEnvelope::new("fabrica", env!("CARGO_PKG_VERSION"), health, summary);
        Ok(ReadyReport {
            project_root: resolved.root,
            envelope,
            ecosystems,
            skipped_file_count: repo_ecos.skipped_file_count,
            skipped_entries: repo_ecos.skipped_entries,
            symlink_escapes: repo_ecos.symlink_escapes,
        })
    }
}
