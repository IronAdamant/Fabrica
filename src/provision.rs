//! Interactive-TTY human-only toolchain provisioner (`InteractiveProvisioner`).
//!
//! First principles: strictly CLI-only (NEVER exposed over `fabrica-mcp`).
//! Refuses execution whenever ANY AI agent-session environment variable is set
//! (`CLAUDECODE`, `CLAUDE_CODE_*`, `ANTIGRAVITY_*`, `MEM_HARNESS=1`), whenever
//! stdin or stdout is not an interactive terminal (`IsTerminal`), or whenever
//! the repository's tracked git worktree is dirty before OR after installation.
//! Executes verified native package manager argv directly (zero shell pipes,
//! mandatory `npm_config_ignore_scripts=true`, `--locked`, `--exact --id`).

use std::collections::BTreeSet;
use std::env;
use std::io::{self, BufRead, IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::catalog::{ChannelRecipe, ToolCatalog, ToolSpec};
use crate::ecosystems::{resolve_project_root, RepoEcosystems};
use crate::git_exec::GitExec;
use crate::velum::os_tools::{probe_binary, ToolLedgerState};
use crate::velum::root::normalize_separators;

/// Runtime environment snapshot evaluated by `InteractiveProvisioner`.
#[derive(Debug, Clone)]
pub struct ProvisionEnv {
    pub is_stdin_tty: bool,
    pub is_stdout_tty: bool,
    pub env_vars: Vec<(String, String)>,
    pub host_os: String,
    pub dry_run: bool,
    /// Optional explicit set of installed native package-manager binaries (for tests).
    /// When `None`, probes live host `PATH` via `velum::os_tools::probe_binary`.
    pub available_managers: Option<Vec<String>>,
}

impl ProvisionEnv {
    /// Captures live host TTY flags and environment variables.
    pub fn from_host(dry_run: bool) -> Self {
        let host_os = if cfg!(windows) {
            "windows"
        } else if cfg!(target_os = "macos") {
            "macos"
        } else {
            "linux"
        };
        Self {
            is_stdin_tty: io::stdin().is_terminal(),
            is_stdout_tty: io::stdout().is_terminal(),
            env_vars: env::vars().collect(),
            host_os: host_os.to_string(),
            dry_run,
            available_managers: None,
        }
    }

    fn has_manager_binary(&self, bin: &str) -> bool {
        match &self.available_managers {
            Some(list) => list.iter().any(|m| m.eq_ignore_ascii_case(bin)),
            None => probe_binary(bin) == ToolLedgerState::Pass,
        }
    }
}

/// Request arguments for `InteractiveProvisioner::run`.
#[derive(Debug, Clone)]
pub struct ProvisionRequest {
    pub project_root: Option<PathBuf>,
    pub allow_home_root: bool,
    pub categories: Vec<String>,
}

/// One planned or executed verified native package-channel step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProvisionStep {
    pub tool: String,
    pub category: String,
    pub manager: String,
    pub argv: Vec<String>,
    pub isolate_shim: bool,
    pub executed: bool,
}

/// Outcome returned when interactive provisioning finishes cleanly (or is cancelled).
#[derive(Debug, Clone)]
pub struct ProvisionOutcome {
    pub project_root: PathBuf,
    pub cancelled: bool,
    pub dry_run: bool,
    pub steps: Vec<ProvisionStep>,
}

/// Structured fail-closed refusal or execution error for `provision`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProvisionError {
    AgentSessionRefused(String),
    NonInteractiveTty(String),
    InvalidRoot(String),
    DirtyWorktreePre(String),
    DirtyWorktreePost(String),
    PolicyViolation(String),
    ChannelFailed(String),
    Io(String),
}

impl std::fmt::Display for ProvisionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ProvisionError::AgentSessionRefused(m) => {
                write!(f, "refused in agent session environment: {m}")
            }
            ProvisionError::NonInteractiveTty(m) => write!(f, "interactive TTY required: {m}"),
            ProvisionError::InvalidRoot(m) => write!(f, "invalid repository root: {m}"),
            ProvisionError::DirtyWorktreePre(m) => {
                write!(f, "dirty tracked git worktree before provision: {m}")
            }
            ProvisionError::DirtyWorktreePost(m) => {
                write!(f, "tracked git worktree became dirty after provision: {m}")
            }
            ProvisionError::PolicyViolation(m) => write!(f, "policy violation: {m}"),
            ProvisionError::ChannelFailed(m) => write!(f, "native installer failed: {m}"),
            ProvisionError::Io(m) => write!(f, "I/O error: {m}"),
        }
    }
}

impl std::error::Error for ProvisionError {}

/// Checks whether `env_vars` contains any AI-agent or subagent session environment indicator.
///
/// Hard-refuses `CLAUDECODE`, `CLAUDE_CODE_*`, `ANTIGRAVITY_*`, `LEGATUS_SUBAGENT`,
/// `LEGATUS_RUN_ID`, `LEGATUS_TIER`, `LEGATUS_ROLE`, `MEM_HARNESS_SUBAGENT`,
/// `HARNESS_SUBAGENT`, `SWARM_WORKER`, and non-`"0"`/`"false"` `MEM_HARNESS`
/// (all case-insensitive).
pub fn detect_agent_session(env_vars: &[(String, String)]) -> Option<String> {
    for (k, v) in env_vars {
        let key_up = k.to_ascii_uppercase();
        let val_trim = v.trim();
        let active_val =
            !val_trim.is_empty() && val_trim != "0" && !val_trim.eq_ignore_ascii_case("false");
        if !active_val {
            continue;
        }
        let matched = matches!(
            key_up.as_str(),
            "CLAUDECODE"
                | "CLAUDE_SUBAGENT"
                | "CLAUDE_AGENT_ID"
                | "CLAUDE_CODE_SUBAGENT"
                | "AGY_SUBAGENT_ID"
                | "CODEX_SANDBOX"
                | "GEMINI_CLI_SUBAGENT"
                | "IS_SUBAGENT"
                | "SUBAGENT_SESSION"
                | "SUBAGENT_ID"
                | "AGENT_ROLE"
                | "AGENT_TIER"
                | "MEM_HARNESS"
                | "MEM_HARNESS_SUBAGENT"
                | "MEM_HARNESS_AGENT_ID"
                | "HARNESS_SUBAGENT"
                | "LEGATUS_SUBAGENT"
                | "LEGATUS_RUN_ID"
                | "LEGATUS_TIER"
                | "LEGATUS_ROLE"
                | "SWARM_WORKER"
        ) || key_up.starts_with("CLAUDE_CODE_")
            || key_up.starts_with("ANTIGRAVITY_")
            || key_up.starts_with("AGY_");
        if matched {
            return Some(format!("{k}={val_trim}"));
        }
    }
    None
}

/// Runs `git --no-optional-locks status --short --untracked-files=no` and fails
/// closed if git fails or any tracked file has staged/unstaged modifications.
pub fn verify_clean_tracked_worktree(git_root: &Path) -> Result<(), String> {
    let out = GitExec::run_output(git_root, &["status", "--short", "--untracked-files=no"])?;
    if !out.status.success() {
        return Err(format!(
            "git status exited {}: {}",
            out.status.code().unwrap_or(-1),
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    let dirty = String::from_utf8_lossy(&out.stdout);
    let trimmed = dirty.trim();
    if !trimmed.is_empty() {
        return Err(format!(
            "tracked changes detected ({}); commit or stash before provisioning",
            trimmed.lines().next().unwrap_or(trimmed)
        ));
    }
    Ok(())
}

/// Strictly interactive-TTY explicit-consent toolchain provisioner.
pub struct InteractiveProvisioner<'a> {
    catalog: &'a ToolCatalog,
}

impl<'a> InteractiveProvisioner<'a> {
    /// Creates a provisioner backed by a validated `ToolCatalog`.
    pub fn new(catalog: &'a ToolCatalog) -> Self {
        Self { catalog }
    }

    /// Executes the interactive provisioning workflow with pre/post clean-tree gates.
    pub fn run<R: BufRead, W: Write>(
        &self,
        req: &ProvisionRequest,
        prov_env: &ProvisionEnv,
        reader: &mut R,
        writer: &mut W,
    ) -> Result<ProvisionOutcome, ProvisionError> {
        if let Some(reason) = detect_agent_session(&prov_env.env_vars) {
            return Err(ProvisionError::AgentSessionRefused(format!(
                "{reason}; fabrica provision is strictly interactive human-only"
            )));
        }
        if !prov_env.is_stdin_tty || !prov_env.is_stdout_tty {
            return Err(ProvisionError::NonInteractiveTty(
                "both stdin and stdout must be live interactive terminals".to_string(),
            ));
        }

        let resolved = resolve_project_root(req.project_root.as_deref(), req.allow_home_root, true)
            .map_err(ProvisionError::InvalidRoot)?;
        verify_clean_tracked_worktree(&resolved.root).map_err(ProvisionError::DirtyWorktreePre)?;

        let ecos = RepoEcosystems::detect(&resolved, req.allow_home_root)
            .map_err(ProvisionError::InvalidRoot)?;

        let selected_categories = self.select_categories(req, &ecos.ecosystems, reader, writer)?;
        if selected_categories.is_empty() {
            return Ok(ProvisionOutcome {
                project_root: resolved.root,
                cancelled: true,
                dry_run: prov_env.dry_run,
                steps: Vec::new(),
            });
        }

        let plan = self.build_plan(&selected_categories, prov_env)?;
        if plan.is_empty() {
            let _ = writeln!(
                writer,
                "No verified native channel recipes matched categories {:?} on '{}'.",
                selected_categories, prov_env.host_os
            );
            return Ok(ProvisionOutcome {
                project_root: resolved.root,
                cancelled: false,
                dry_run: prov_env.dry_run,
                steps: Vec::new(),
            });
        }

        write_plan_summary(writer, &resolved.root, &plan, prov_env.dry_run)
            .map_err(|e| ProvisionError::Io(e.to_string()))?;

        if !confirm_execution(reader, writer, prov_env.dry_run)? {
            return Ok(ProvisionOutcome {
                project_root: resolved.root,
                cancelled: true,
                dry_run: prov_env.dry_run,
                steps: plan,
            });
        }

        let mut completed = Vec::with_capacity(plan.len());
        for mut step in plan {
            ToolCatalog::validate_command_tokens(&step.argv)
                .map_err(ProvisionError::PolicyViolation)?;
            if !prov_env.dry_run {
                execute_verified_recipe(&step)?;
                step.executed = true;
            }
            completed.push(step);
        }

        // Post-provision tracked worktree guard: fail closed if anything dirtied tracked files.
        verify_clean_tracked_worktree(&resolved.root).map_err(ProvisionError::DirtyWorktreePost)?;

        Ok(ProvisionOutcome {
            project_root: resolved.root,
            cancelled: false,
            dry_run: prov_env.dry_run,
            steps: completed,
        })
    }

    fn select_categories<R: BufRead, W: Write>(
        &self,
        req: &ProvisionRequest,
        detected: &[crate::catalog::EcosystemKind],
        reader: &mut R,
        writer: &mut W,
    ) -> Result<Vec<String>, ProvisionError> {
        let valid: BTreeSet<String> = self.catalog.categories().into_iter().collect();
        if !req.categories.is_empty() {
            let mut out = Vec::new();
            for cat in &req.categories {
                if !valid.contains(cat) {
                    return Err(ProvisionError::PolicyViolation(format!(
                        "unknown provisioning category '{cat}'"
                    )));
                }
                if !out.contains(cat) {
                    out.push(cat.clone());
                }
            }
            return Ok(out);
        }

        let mut recommended = vec!["core-secops".to_string(), "docs-hygiene".to_string()];
        for eco in detected {
            let slug = eco.as_str().to_string();
            if valid.contains(&slug) && !recommended.contains(&slug) {
                recommended.push(slug);
            }
        }
        writeln!(
            writer,
            "Available categories: {}",
            self.catalog.categories().join(", ")
        )
        .map_err(|e| ProvisionError::Io(e.to_string()))?;
        write!(
            writer,
            "Enter comma-separated categories [default: {}] (or 'q' to cancel): ",
            recommended.join(",")
        )
        .map_err(|e| ProvisionError::Io(e.to_string()))?;
        writer
            .flush()
            .map_err(|e| ProvisionError::Io(e.to_string()))?;

        let mut line = String::new();
        reader
            .read_line(&mut line)
            .map_err(|e| ProvisionError::Io(e.to_string()))?;
        let trimmed = line.trim();
        if trimmed.eq_ignore_ascii_case("q") || trimmed.eq_ignore_ascii_case("quit") {
            return Ok(Vec::new());
        }
        if trimmed.is_empty() {
            return Ok(recommended);
        }
        let mut chosen = Vec::new();
        for part in trimmed.split(',').map(str::trim).filter(|s| !s.is_empty()) {
            if !valid.contains(part) {
                return Err(ProvisionError::PolicyViolation(format!(
                    "unknown provisioning category '{part}'"
                )));
            }
            if !chosen.iter().any(|c| c == part) {
                chosen.push(part.to_string());
            }
        }
        Ok(chosen)
    }

    fn build_plan(
        &self,
        categories: &[String],
        prov_env: &ProvisionEnv,
    ) -> Result<Vec<ProvisionStep>, ProvisionError> {
        let mut steps = Vec::new();
        for spec in self.catalog.tools() {
            if !categories.iter().any(|c| c == &spec.category) {
                continue;
            }
            if let Some(recipe) = pick_recipe(spec, prov_env) {
                ToolCatalog::validate_command_tokens(&recipe.argv)
                    .map_err(ProvisionError::PolicyViolation)?;
                steps.push(ProvisionStep {
                    tool: spec.name.clone(),
                    category: spec.category.clone(),
                    manager: recipe.manager.clone(),
                    argv: recipe.argv.clone(),
                    isolate_shim: spec.isolate_shim,
                    executed: false,
                });
            }
        }
        Ok(steps)
    }
}

fn pick_recipe<'a>(spec: &'a ToolSpec, prov_env: &ProvisionEnv) -> Option<&'a ChannelRecipe> {
    spec.select_recipe(&prov_env.host_os, |bin| prov_env.has_manager_binary(bin))
}

fn write_plan_summary<W: Write>(
    writer: &mut W,
    root: &Path,
    plan: &[ProvisionStep],
    dry_run: bool,
) -> io::Result<()> {
    writeln!(
        writer,
        "Fabrica provision plan (root={}, dry_run={}):",
        normalize_separators(root),
        dry_run
    )?;
    for step in plan {
        let shim_note = if step.isolate_shim {
            " [shim-isolated: never shadow host clang]"
        } else {
            ""
        };
        writeln!(
            writer,
            "  - {} ({}): {}{}",
            step.tool,
            step.category,
            step.argv.join(" "),
            shim_note
        )?;
    }
    Ok(())
}

fn confirm_execution<R: BufRead, W: Write>(
    reader: &mut R,
    writer: &mut W,
    dry_run: bool,
) -> Result<bool, ProvisionError> {
    let prompt = if dry_run {
        "Confirm dry-run plan? [y/N]: "
    } else {
        "Execute verified native installs above? [y/N]: "
    };
    write!(writer, "{prompt}").map_err(|e| ProvisionError::Io(e.to_string()))?;
    writer
        .flush()
        .map_err(|e| ProvisionError::Io(e.to_string()))?;
    let mut line = String::new();
    reader
        .read_line(&mut line)
        .map_err(|e| ProvisionError::Io(e.to_string()))?;
    let ans = line.trim();
    Ok(ans.eq_ignore_ascii_case("y") || ans.eq_ignore_ascii_case("yes"))
}

fn execute_verified_recipe(step: &ProvisionStep) -> Result<(), ProvisionError> {
    let program = step
        .argv
        .first()
        .ok_or_else(|| ProvisionError::PolicyViolation("empty argv".to_string()))?;
    let status = Command::new(program)
        .args(&step.argv[1..])
        // Enforce npm ignore-scripts and deterministic Homebrew behavior globally.
        .env("npm_config_ignore_scripts", "true")
        .env("HOMEBREW_NO_AUTO_UPDATE", "1")
        .stdin(Stdio::inherit())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .status()
        .map_err(|e| {
            ProvisionError::ChannelFailed(format!(
                "failed to spawn '{}' for '{}': {e}",
                program, step.tool
            ))
        })?;
    if !status.success() {
        return Err(ProvisionError::ChannelFailed(format!(
            "'{}' exited with code {} while installing '{}'",
            program,
            status.code().unwrap_or(-1),
            step.tool
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn agent_env_detector_handles_case_and_zero_disable() {
        assert!(detect_agent_session(&[("mem_harness".into(), "0".into())]).is_none());
        assert!(detect_agent_session(&[("MEM_HARNESS".into(), "false".into())]).is_none());
        assert!(detect_agent_session(&[("CLAUDECODE".into(), "0".into())]).is_none());
        assert!(detect_agent_session(&[("LEGATUS_SUBAGENT".into(), "false".into())]).is_none());
        assert!(detect_agent_session(&[("antigravity_session".into(), "yes".into())]).is_some());
        assert!(detect_agent_session(&[("claude_code_task".into(), "1".into())]).is_some());
        assert!(detect_agent_session(&[("MEM_HARNESS".into(), "1".into())]).is_some());
        assert!(detect_agent_session(&[("mem_harness".into(), "yes".into())]).is_some());
        assert!(detect_agent_session(&[("legatus_subagent".into(), "1".into())]).is_some());
        assert!(detect_agent_session(&[("MEM_HARNESS_SUBAGENT".into(), "1".into())]).is_some());
        assert!(detect_agent_session(&[("harness_subagent".into(), "true".into())]).is_some());
        assert!(detect_agent_session(&[("swarm_worker".into(), "w1".into())]).is_some());
        assert!(detect_agent_session(&[("LEGATUS_RUN_ID".into(), "leg-123".into())]).is_some());
    }
}
