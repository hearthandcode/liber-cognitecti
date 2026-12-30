//! The runtime bundle contracts — the typed shapes.
//!
//! Port of `contracts.ts`. The wire shape is preserved exactly (field
//! names in kebab/snake as the reference serializes them) so the
//! canonical JSON and digests match byte-for-byte.

use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const SELECTION_SCHEMA: &str = "hcc.runtime-selection.v1";
pub const CATALOG_SCHEMA: &str = "hcc.runtime-catalog.v1";
pub const BUNDLE_SCHEMA: &str = "hcc.runtime-bundle.v1";

/// A pinned source file: path + digest. The compiler verifies every
/// pin against actual bytes; a mismatch is tamper detection, not a
/// re-pin opportunity.
///
/// `kind` is an optional source-role tag (e.g. `"persona-layer"` for the
/// veil kernel, a source outside the kernel projection). It is accepted at
/// the SOURCE level and stripped at the snapshot boundary (the compiled
/// bundle's snapshot files carry only `path`/`sha256`/`base64`), per the
/// porting contract. Unknown kinds do not change module semantics.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SourceFile {
    pub path: String,
    pub sha256: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
}

/// One catalog module.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RuntimeModule {
    pub id: String,
    pub version: String,
    pub source: SourceFile,
    pub foundation: bool,
    #[serde(default)]
    pub requires: Vec<String>,
    #[serde(default)]
    pub conflicts: Vec<String>,
    #[serde(default)]
    pub children: Vec<String>,
    #[serde(default)]
    pub tools: Vec<String>,
    #[serde(default)]
    pub skills: Vec<String>,
    #[serde(default)]
    pub templates: Vec<String>,
    #[serde(default)]
    pub adapters: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recurse: Option<RecurseSpec>,
    #[serde(default, rename = "interface", skip_serializing_if = "Option::is_none")]
    pub interface: Option<Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RecurseSpec {
    #[serde(rename = "moduleId")]
    pub module_id: String,
    pub depth: i64,
    #[serde(rename = "baseCaseModuleId")]
    pub base_case_module_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RuntimeTemplate {
    pub id: String,
    pub version: String,
    pub source: SourceFile,
    #[serde(default)]
    pub parameters: Value,
    #[serde(default, rename = "adapterId", skip_serializing_if = "Option::is_none")]
    pub adapter_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reference: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aliases: Option<Vec<String>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RuntimeSkill {
    pub id: String,
    pub version: String,
    pub category: String,
    pub source: SourceFile,
    #[serde(default)]
    pub support: Vec<SourceFile>,
    #[serde(
        default,
        rename = "requiresTools",
        skip_serializing_if = "Option::is_none"
    )]
    pub requires_tools: Option<Vec<String>>,
    #[serde(
        default,
        rename = "requiresAdapters",
        skip_serializing_if = "Option::is_none"
    )]
    pub requires_adapters: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reference: Option<Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RuntimeTool {
    pub id: String,
    pub version: String,
    pub description: String,
    pub parameters: Value,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RuntimeAdapter {
    pub id: String,
    pub version: String,
    pub source: SourceFile,
    #[serde(default)]
    pub support: Vec<SourceFile>,
    pub hook: String,
    #[serde(rename = "requiresTools")]
    pub requires_tools: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub files: Option<Vec<SnapshotFile>>,
}

/// The catalog: the closed registry of everything selectable.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RuntimeCatalog {
    #[serde(rename = "schema_version")]
    pub schema_version: String,
    #[serde(default)]
    pub modules: Vec<RuntimeModule>,
    #[serde(default)]
    pub templates: Vec<RuntimeTemplate>,
    #[serde(default)]
    pub skills: Vec<RuntimeSkill>,
    #[serde(default)]
    pub tools: Vec<RuntimeTool>,
    #[serde(default)]
    pub adapters: Vec<RuntimeAdapter>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schemas: Option<Vec<Value>>,
}

/// The selection: what a runtime is made of.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RuntimeSelection {
    #[serde(rename = "schema_version")]
    pub schema_version: String,
    #[serde(default)]
    pub modules: Vec<String>,
    #[serde(default)]
    pub templates: Vec<String>,
    #[serde(default)]
    pub skills: Vec<String>,
    #[serde(default)]
    pub tools: Vec<String>,
    #[serde(default)]
    pub adapters: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schemas: Option<Vec<String>>,
    pub limits: SelectionLimits,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SelectionLimits {
    #[serde(rename = "maxDepth")]
    pub max_depth: i64,
    #[serde(rename = "maxNodes")]
    pub max_nodes: i64,
    #[serde(rename = "maxBytes")]
    pub max_bytes: i64,
}

/// A snapshot file: the source pin plus its bytes, base64-encoded
/// exactly as the reference serializes them.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SnapshotFile {
    pub path: String,
    pub sha256: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bytes: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base64: Option<String>,
}

/// The tokenizer surface the measure step needs. The count is a host
/// seam (a pinned subprocess in the reference).
pub struct RuntimeTargetTokenizer {
    pub id: String,
    pub revision: String,
}
