//! Embedded Velum v0.3.6 core subset for Fabrica.
//!
//! All sibling leaf modules are copied verbatim from Velum v0.3.6 and verified
//! via velum embed-check src/velum and tests/velum_copy.rs.

#![allow(dead_code)]

pub mod compact;
pub mod crypto;
pub mod fence;
pub mod git_config;
pub mod git_union;
pub mod health;
pub mod json;
pub mod json_parse;
pub mod mcp;
pub mod mcp_dispatch;
pub mod os_tools;
pub mod os_tools_resolve;
pub mod root;
pub mod stamp;
pub mod toml;
pub mod toml_parse;
pub mod toml_scalar;
pub mod unicode;
pub mod unicode_nfkc;
pub mod unicode_tables;
