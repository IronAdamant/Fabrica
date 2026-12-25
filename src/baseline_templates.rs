//! Compiled-in greenfield starter templates (`BaselinePack`).
//!
//! First principles: separated from `BaselineManager` copier logic so every
//! module stays strictly `<500` LOC and maintains single responsibility.
//! Includes `.clang-format` (fenced strictly to C/C++/HLSL/GLSL), `.clang-tidy`,
//! `Directory.Build.props`, starter `tools/ast-grep/` anti-smuggling rule packs,
//! and `!ENABLE_SANITIZERS` / Miri allocator disablement guard templates.

use crate::catalog::EcosystemKind;
use crate::ecosystems::RepoEcosystems;

/// One starter baseline template owned by `BaselinePack`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BaselineTemplate {
    pub rel_path: &'static str,
    pub description: &'static str,
    pub content: &'static str,
}

/// Collection of vetted commit-zero starter baselines compiled directly into Fabrica.
pub struct BaselinePack;

impl BaselinePack {
    /// Returns whether `.clang-format` is permitted for `ecos`.
    ///
    /// Strictly fenced to C/C++/HLSL/GLSL repositories ONLY: never written for
    /// WGSL/WESL or Godot repos even when shader files are present.
    pub fn clang_format_decision(ecos: &RepoEcosystems) -> Result<bool, &'static str> {
        if ecos.has_godot {
            return Err("fenced: Godot repository excluded from .clang-format");
        }
        if ecos.has_wgsl_or_wesl && !ecos.has_c_cpp && !ecos.has_hlsl_or_glsl {
            return Err("fenced: WGSL/WESL shader repository excluded from .clang-format");
        }
        if ecos.has_c_cpp || ecos.has_hlsl_or_glsl {
            Ok(true)
        } else {
            Ok(false)
        }
    }

    /// Selects the exact greenfield baseline templates applicable to `ecos`.
    pub fn templates_for(ecos: &RepoEcosystems) -> Vec<BaselineTemplate> {
        let mut out = Vec::new();
        if Self::clang_format_decision(ecos) == Ok(true) {
            out.push(CLANG_FORMAT_TEMPLATE);
        }
        if ecos.has_c_cpp || ecos.ecosystems.contains(&EcosystemKind::Cpp) {
            out.push(CLANG_TIDY_TEMPLATE);
            out.push(CMAKE_SANITIZER_ALLOCATOR_GUARD);
        }
        if ecos.ecosystems.contains(&EcosystemKind::Dotnet) {
            out.push(DIRECTORY_BUILD_PROPS_TEMPLATE);
        }
        if ecos.ecosystems.contains(&EcosystemKind::Rust) {
            out.push(RUST_SANITIZER_ALLOCATOR_GUARD);
        }
        // Universal starter anti-smuggling `ast-grep` rule pack aligned with Chisel RunnerGate.
        out.push(AST_GREP_CONFIG_TEMPLATE);
        out.push(AST_GREP_NO_SUPPRESSION_RULE);
        out.push(AST_GREP_NO_PIPE_TO_SHELL_RULE);
        out
    }
}

const CLANG_FORMAT_TEMPLATE: BaselineTemplate = BaselineTemplate {
    rel_path: ".clang-format",
    description: "Deterministic LLVM-based C/C++/HLSL/GLSL formatter baseline",
    content: "\
# Fabrica greenfield baseline (fenced strictly to C/C++/HLSL/GLSL).
# Never applied to WGSL/WESL/Godot repositories; never overwrites existing files.
---
BasedOnStyle: LLVM
Language: Cpp
Standard: c++20
ColumnLimit: 100
IndentWidth: 4
PointerAlignment: Left
SortIncludes: CaseSensitive
BreakBeforeBraces: Attach
AllowShortFunctionsOnASingleLine: Empty
ReflowComments: false
...
",
};

const CLANG_TIDY_TEMPLATE: BaselineTemplate = BaselineTemplate {
    rel_path: ".clang-tidy",
    description: "C/C++ static analysis baseline for commit-zero hygiene",
    content: "\
# Fabrica greenfield C/C++ static-analysis baseline.
---
Checks: >
  -*,
  bugprone-*,
  cert-*,
  clang-analyzer-*,
  misc-*,
  modernize-*,
  performance-*,
  -modernize-use-trailing-return-type
WarningsAsErrors: 'bugprone-*,clang-analyzer-*'
HeaderFilterRegex: '^(src|include)/.*'
FormatStyle: file
...
",
};

const DIRECTORY_BUILD_PROPS_TEMPLATE: BaselineTemplate = BaselineTemplate {
    rel_path: "Directory.Build.props",
    description: ".NET deterministic build and analyzer baseline",
    content: "\
<!-- Fabrica greenfield .NET baseline (never overwrites existing brownfield props) -->
<Project>
  <PropertyGroup>
    <Deterministic>true</Deterministic>
    <TreatWarningsAsErrors>true</TreatWarningsAsErrors>
    <AnalysisMode>All</AnalysisMode>
    <EnforceCodeStyleInBuild>true</EnforceCodeStyleInBuild>
    <Nullable>enable</Nullable>
    <ImplicitUsings>disable</ImplicitUsings>
    <ContinuousIntegrationBuild Condition=\"'$(CI)' == 'true'\">true</ContinuousIntegrationBuild>
  </PropertyGroup>
</Project>
",
};

const AST_GREP_CONFIG_TEMPLATE: BaselineTemplate = BaselineTemplate {
    rel_path: "tools/ast-grep/sgconfig.yml",
    description: "Starter ast-grep configuration consumed by Chisel RunnerGate",
    content: "\
# Fabrica starter ast-grep configuration (offline structural anti-smuggling gate)
ruleDirs:
  - rules
",
};

const AST_GREP_NO_SUPPRESSION_RULE: BaselineTemplate = BaselineTemplate {
    rel_path: "tools/ast-grep/rules/no-suppression-smuggling.yml",
    description: "Anti-smuggling ast-grep rule blocking blanket warning suppressions",
    content: "\
id: fabrica-no-blanket-rust-allow-warnings
language: Rust
severity: error
message: Blanket warning or Clippy suppression smuggles broken code past gates.
rule:
  any:
    - pattern: '#[allow(warnings)]'
    - pattern: '#![allow(warnings)]'
    - pattern: '#[allow(clippy::all)]'
    - pattern: '#![allow(clippy::all)]'
",
};

const AST_GREP_NO_PIPE_TO_SHELL_RULE: BaselineTemplate = BaselineTemplate {
    rel_path: "tools/ast-grep/rules/no-pipe-to-shell.yml",
    description: "Anti-smuggling ast-grep rule blocking curl/wget pipe-to-shell scripts",
    content: "\
id: fabrica-no-pipe-to-shell
language: Bash
severity: error
message: Pipe-to-shell installers (curl|sh, wget|sh) are forbidden by SecOps policy.
rule:
  kind: pipeline
  has:
    kind: command
    regex: '^(curl|wget)\\b'
  has:
    kind: command
    regex: '^(sh|bash|zsh|dash)\\b'
",
};

const CMAKE_SANITIZER_ALLOCATOR_GUARD: BaselineTemplate = BaselineTemplate {
    rel_path: "cmake/SanitizerAllocatorGuard.cmake",
    description: "CMake !ENABLE_SANITIZERS custom-allocator disablement guard",
    content: "\
# Fabrica sanitizer-gated allocator guard.
# Disables custom host allocators (mimalloc/jemalloc) whenever ASan/TSan/UBSan
# is active so sanitizers can intercept every allocation cleanly.
option(ENABLE_SANITIZERS \"Build with ASan/UBSan/TSan instrumentation\" OFF)
option(ENABLE_CUSTOM_ALLOCATOR \"Link custom host allocator when sanitizers are off\" OFF)

if(ENABLE_SANITIZERS)
    set(FABRICA_USE_CUSTOM_ALLOCATOR OFF CACHE BOOL \"Disabled under sanitizers\" FORCE)
    message(STATUS \"Fabrica guard: ENABLE_SANITIZERS=ON -> custom allocator disabled\")
elseif(ENABLE_CUSTOM_ALLOCATOR)
    set(FABRICA_USE_CUSTOM_ALLOCATOR ON CACHE BOOL \"Custom allocator enabled\" FORCE)
else()
    set(FABRICA_USE_CUSTOM_ALLOCATOR OFF CACHE BOOL \"Default system allocator\" FORCE)
endif()
",
};

const RUST_SANITIZER_ALLOCATOR_GUARD: BaselineTemplate = BaselineTemplate {
    rel_path: "tools/fabrica/allocator_guard.rs.template",
    description: "Rust !ENABLE_SANITIZERS / not(miri) global allocator guard template",
    content: "\
// Fabrica sanitizer & Miri allocator disablement guard template.
// Copy into your binary crate root only if adopting an opt-in custom allocator.
// Never override the host allocator under Miri or sanitizer builds.
//
// #[cfg(all(
//     not(miri),
//     not(feature = \"sanitizers\"),
//     feature = \"custom-allocator\",
// ))]
// #[global_allocator]
// static GLOBAL: CustomAllocator = CustomAllocator::new();
",
};
