//! Embedded declarative offline toolchain catalog (`ToolCatalog`).
//!
//! First principles: provisioning metadata is compiled directly into the binary
//! via `include_str!("catalog.toml")` and parsed with `velum::toml` so `probe`
//! and `audit` perform zero network fetches. Every install recipe is explicit
//! native package-manager argv validated against pipe-to-shell patterns.

use crate::velum::toml::{parse as parse_toml, TomlValue};

/// Compiled-in declarative TOML catalog (zero runtime network/disk fetches).
const EMBEDDED_CATALOG_TOML: &str = include_str!("catalog.toml");

/// Supported repository ecosystems detected from working-tree manifests.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum EcosystemKind {
    Rust,
    Cpp,
    Go,
    Dotnet,
    Python,
    Php,
    Node,
    Containers,
    Shaders,
    Terraform,
}

impl EcosystemKind {
    /// All ten supported ecosystems in canonical order.
    pub const ALL: [EcosystemKind; 10] = [
        EcosystemKind::Rust,
        EcosystemKind::Cpp,
        EcosystemKind::Go,
        EcosystemKind::Dotnet,
        EcosystemKind::Python,
        EcosystemKind::Php,
        EcosystemKind::Node,
        EcosystemKind::Containers,
        EcosystemKind::Shaders,
        EcosystemKind::Terraform,
    ];

    /// Canonical lowercase ecosystem slug.
    pub fn as_str(self) -> &'static str {
        match self {
            EcosystemKind::Rust => "rust",
            EcosystemKind::Cpp => "cpp",
            EcosystemKind::Go => "go",
            EcosystemKind::Dotnet => "dotnet",
            EcosystemKind::Python => "python",
            EcosystemKind::Php => "php",
            EcosystemKind::Node => "node",
            EcosystemKind::Containers => "containers",
            EcosystemKind::Shaders => "shaders",
            EcosystemKind::Terraform => "terraform",
        }
    }

    /// Parses an ecosystem slug from catalog TOML.
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "rust" => Some(EcosystemKind::Rust),
            "cpp" => Some(EcosystemKind::Cpp),
            "go" => Some(EcosystemKind::Go),
            "dotnet" => Some(EcosystemKind::Dotnet),
            "python" => Some(EcosystemKind::Python),
            "php" => Some(EcosystemKind::Php),
            "node" => Some(EcosystemKind::Node),
            "containers" => Some(EcosystemKind::Containers),
            "shaders" => Some(EcosystemKind::Shaders),
            "terraform" => Some(EcosystemKind::Terraform),
            _ => None,
        }
    }
}

/// Verified native OS/language package manager command (strict argv, no shell).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChannelRecipe {
    pub os: String,
    pub manager: String,
    pub argv: Vec<String>,
}

/// Declarative entry describing one offline developer CLI in the catalog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolSpec {
    pub name: String,
    pub binaries: Vec<String>,
    pub stage: String,
    pub category: String,
    pub ecosystems: Vec<String>,
    pub version_args: Vec<String>,
    pub channel_summary: String,
    pub spdx_license: String,
    pub license_category: String,
    pub offline_flags: Vec<String>,
    pub supported_os: Vec<String>,
    pub isolate_shim: bool,
    pub channels: Vec<ChannelRecipe>,
}

impl ToolSpec {
    /// Returns `true` if this tool applies to every repository regardless of ecosystem.
    pub fn is_universal(&self) -> bool {
        self.ecosystems.iter().any(|e| e == "*")
    }

    /// Returns `true` if this tool applies to any ecosystem in `active`.
    pub fn matches_ecosystems(&self, active: &[EcosystemKind]) -> bool {
        self.is_universal()
            || active
                .iter()
                .any(|eco| self.ecosystems.iter().any(|e| e == eco.as_str()))
    }

    /// Returns `true` if this tool is supported on `host_os` (`windows|linux|macos`).
    pub fn supports_os(&self, host_os: &str) -> bool {
        self.supported_os.iter().any(|o| o == host_os)
    }

    /// Returns the preferred verified install recipe for `host_os`, if defined.
    pub fn preferred_recipe(&self, host_os: &str) -> Option<&ChannelRecipe> {
        self.select_recipe(host_os, |_| false)
    }

    /// Selects a verified install recipe for `host_os`, preferring a recipe whose
    /// native manager binary (`argv[0]`) is installed on the host (`has_bin`), and
    /// falling back deterministically to the first `host_os` or `"any"` recipe.
    pub fn select_recipe<F: Fn(&str) -> bool>(
        &self,
        host_os: &str,
        has_bin: F,
    ) -> Option<&ChannelRecipe> {
        let bin_ok = |c: &&ChannelRecipe| c.argv.first().is_some_and(|b| has_bin(b));
        self.channels
            .iter()
            .find(|c| c.os == host_os && bin_ok(c))
            .or_else(|| self.channels.iter().find(|c| c.os == "any" && bin_ok(c)))
            .or_else(|| self.channels.iter().find(|c| c.os == host_os))
            .or_else(|| self.channels.iter().find(|c| c.os == "any"))
    }
}

/// Hard-banned pipe-to-shell and shell-chaining substrings.
const FORBIDDEN_SUBSTRINGS: &[&str] = &[
    "| sh",
    "|sh",
    "| bash",
    "|bash",
    "| zsh",
    "| dash",
    "| iex",
    "|iex",
    "| pwsh",
    "| powershell",
    "invoke-webrequest",
    "invoke-restmethod",
    "invoke-expression",
    "$(",
    "&&",
    "||",
];

/// Hard-banned standalone downloader / shell-eval command tokens.
const FORBIDDEN_TOKENS: &[&str] = &[
    "curl",
    "wget",
    "irm",
    "iwr",
    "iex",
    "sh",
    "bash",
    "zsh",
    "dash",
    "pwsh",
    "powershell",
];

/// Verified native package manager binaries permitted in declarative recipes.
const ALLOWED_MANAGERS: &[&str] = &[
    "winget", "scoop", "apt-get", "apt", "dnf", "pacman", "brew", "cargo", "uv", "go", "npm",
    "rustup", "dotnet", "composer",
];

/// Compiled-in declarative offline toolchain catalog parsed and validated at load time.
#[derive(Debug, Clone)]
pub struct ToolCatalog {
    tools: Vec<ToolSpec>,
}

impl ToolCatalog {
    /// Parses and validates the embedded TOML catalog (zero network calls).
    pub fn load() -> Result<Self, String> {
        Self::from_toml(EMBEDDED_CATALOG_TOML)
    }

    /// Parses and validates a catalog TOML document, rejecting pipe-to-shell recipes.
    pub fn from_toml(raw: &str) -> Result<Self, String> {
        let doc = parse_toml(raw).map_err(|e| format!("catalog TOML parse error: {e}"))?;
        let entries = doc
            .get("tool")
            .and_then(TomlValue::as_array)
            .ok_or_else(|| "catalog missing [[tool]] array".to_string())?;
        let mut tools = Vec::with_capacity(entries.len());
        for entry in entries {
            let spec = parse_tool_spec(entry)?;
            validate_tool_spec(&spec)?;
            tools.push(spec);
        }
        Ok(Self { tools })
    }

    /// Returns all tool specifications in deterministic catalog order.
    pub fn tools(&self) -> &[ToolSpec] {
        &self.tools
    }

    /// Returns tools matching the active repository ecosystems plus universal tools.
    pub fn tools_for_ecosystems(&self, active: &[EcosystemKind]) -> Vec<&ToolSpec> {
        self.tools
            .iter()
            .filter(|t| t.matches_ecosystems(active))
            .collect()
    }

    /// Returns unique provisioning categories in catalog order.
    pub fn categories(&self) -> Vec<String> {
        let mut out = Vec::new();
        for tool in &self.tools {
            if !out.contains(&tool.category) {
                out.push(tool.category.clone());
            }
        }
        out
    }

    /// Validates that a raw command token slice contains zero pipe-to-shell patterns.
    pub fn validate_command_tokens(argv: &[String]) -> Result<(), String> {
        if argv.is_empty() {
            return Err("empty channel command".to_string());
        }
        let program = argv[0].as_str();
        if !ALLOWED_MANAGERS.contains(&program) {
            return Err(format!(
                "unverified installer binary '{program}' is not in verified native channel allowlist"
            ));
        }
        let joined = argv.join(" ").to_ascii_lowercase();
        for bad in FORBIDDEN_SUBSTRINGS {
            if joined.contains(bad) {
                return Err(format!("forbidden pipe-to-shell or shell pattern '{bad}'"));
            }
        }
        for tok in argv {
            if tok.contains('|') || tok.contains(';') || tok.contains('`') || tok.contains('\n') {
                return Err(format!("forbidden shell metacharacter in argument '{tok}'"));
            }
            let lc = tok.to_ascii_lowercase();
            if FORBIDDEN_TOKENS.contains(&lc.as_str()) {
                return Err(format!("forbidden downloader or shell token '{tok}'"));
            }
        }
        if program == "npm" && !argv.iter().any(|a| a == "--ignore-scripts") {
            return Err("npm install recipes must enforce --ignore-scripts".to_string());
        }
        if program == "cargo"
            && argv.get(1).map(String::as_str) == Some("install")
            && !argv.iter().any(|a| a == "--locked")
        {
            return Err("cargo install recipes must enforce --locked".to_string());
        }
        if program == "winget"
            && (!argv.iter().any(|a| a == "--exact") || !argv.iter().any(|a| a == "--id"))
        {
            return Err("winget recipes must enforce --exact --id".to_string());
        }
        Ok(())
    }
}

fn req_str(tbl: &TomlValue, key: &str) -> Result<String, String> {
    tbl.get(key)
        .and_then(TomlValue::as_str)
        .map(str::to_string)
        .ok_or_else(|| format!("missing string field '{key}'"))
}

fn req_str_array(tbl: &TomlValue, key: &str) -> Result<Vec<String>, String> {
    let arr = tbl
        .get(key)
        .and_then(TomlValue::as_array)
        .ok_or_else(|| format!("missing array field '{key}'"))?;
    let mut out = Vec::with_capacity(arr.len());
    for item in arr {
        let s = item
            .as_str()
            .ok_or_else(|| format!("non-string item in '{key}'"))?;
        out.push(s.to_string());
    }
    Ok(out)
}

fn parse_tool_spec(entry: &TomlValue) -> Result<ToolSpec, String> {
    let channels_arr = entry
        .get("channels")
        .and_then(TomlValue::as_array)
        .ok_or_else(|| "tool missing channels array".to_string())?;
    let mut channels = Vec::with_capacity(channels_arr.len());
    for ch in channels_arr {
        channels.push(ChannelRecipe {
            os: req_str(ch, "os")?,
            manager: req_str(ch, "manager")?,
            argv: req_str_array(ch, "argv")?,
        });
    }
    Ok(ToolSpec {
        name: req_str(entry, "name")?,
        binaries: req_str_array(entry, "binaries")?,
        stage: req_str(entry, "stage")?,
        category: req_str(entry, "category")?,
        ecosystems: req_str_array(entry, "ecosystems")?,
        version_args: req_str_array(entry, "version_args")?,
        channel_summary: req_str(entry, "channel_summary")?,
        spdx_license: req_str(entry, "spdx_license")?,
        license_category: req_str(entry, "license_category")?,
        offline_flags: req_str_array(entry, "offline_flags")?,
        supported_os: req_str_array(entry, "supported_os")?,
        isolate_shim: entry
            .get("isolate_shim")
            .and_then(TomlValue::as_bool)
            .unwrap_or(false),
        channels,
    })
}

fn validate_tool_spec(spec: &ToolSpec) -> Result<(), String> {
    let summary_lc = spec.channel_summary.to_ascii_lowercase();
    for bad in FORBIDDEN_SUBSTRINGS {
        if summary_lc.contains(bad) {
            return Err(format!(
                "tool '{}' channel_summary contains forbidden pattern '{bad}'",
                spec.name
            ));
        }
    }
    for tok in summary_lc.split(|c: char| !c.is_ascii_alphanumeric() && c != '-' && c != '_') {
        if FORBIDDEN_TOKENS.contains(&tok) {
            return Err(format!(
                "tool '{}' channel_summary contains forbidden token '{tok}'",
                spec.name
            ));
        }
    }
    if !matches!(
        spec.license_category.as_str(),
        "permissive" | "weak_copyleft_cli" | "strong_copyleft_cli"
    ) {
        return Err(format!(
            "tool '{}' has invalid license_category '{}'",
            spec.name, spec.license_category
        ));
    }
    for ch in &spec.channels {
        ToolCatalog::validate_command_tokens(&ch.argv)
            .map_err(|e| format!("tool '{}' channel '{}': {e}", spec.name, ch.manager))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ecosystem_kind_roundtrips_all_ten_and_catalog_covers_every_ecosystem() {
        let catalog = ToolCatalog::load().expect("embedded catalog loads");
        for eco in EcosystemKind::ALL {
            assert_eq!(EcosystemKind::parse(eco.as_str()), Some(eco));
            let matched = catalog.tools_for_ecosystems(&[eco]);
            assert!(
                matched.iter().any(|t| !t.is_universal()),
                "catalog must include at least one ecosystem-specific tool for {}",
                eco.as_str()
            );
        }
        assert_eq!(EcosystemKind::parse("unknown"), None);
    }
}
