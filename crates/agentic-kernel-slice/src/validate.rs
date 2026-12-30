//! Validation — the closed schemas for selections and catalogs.
//!
//! Port of `validateSelection`/`validateCatalog` from `compiler.ts`.
//! Validation operates on raw JSON values (as the reference does on
//! `unknown`) so malformed input fails with the reference's error
//! messages before any typed parsing.

use crate::contracts::{CATALOG_SCHEMA, SELECTION_SCHEMA};
use serde_json::Value;

pub type VResult = Result<(), String>;

pub fn text_valid(value: &str) -> Result<(), String> {
    if value.is_empty() || value.len() > 4096 {
        return Err("Runtime contract expects bounded nonempty string".to_owned());
    }
    Ok(())
}

fn text(value: &Value) -> Result<&str, String> {
    value
        .as_str()
        .filter(|s| !s.is_empty() && s.len() <= 4096)
        .ok_or_else(|| "Runtime contract expects bounded nonempty string".to_owned())
}

fn ids(value: &Value) -> VResult {
    let Value::Array(items) = value else {
        return Err("Runtime contract expects bounded list".to_owned());
    };
    if items.len() > 10000 {
        return Err("Runtime contract expects bounded list".to_owned());
    }
    let mut seen = std::collections::HashSet::new();
    for id in items {
        text(id)?;
        let s = id.as_str().unwrap_or("");
        if !seen.insert(s.to_owned()) {
            return Err("Duplicate runtime reference".to_owned());
        }
    }
    Ok(())
}

pub fn safe_path(path: &str) -> VResult {
    if path.starts_with('/')
        || path.contains('\\')
        || path
            .split('/')
            .any(|p| p.is_empty() || p == "." || p == "..")
    {
        return Err("Unsafe runtime source path".to_owned());
    }
    Ok(())
}

fn source(value: &Value) -> VResult {
    // `kind` is the optional source-role tag (v7.10: "persona-layer" for the
    // veil kernel — a source outside the kernel projection). Accepted at the
    // source level; stripped at the snapshot boundary.
    record_exact(value, &["path", "sha256"], &["kind"])?;
    let path = text(&value["path"])?;
    safe_path(path)?;
    let sha = value["sha256"].as_str().unwrap_or("");
    if sha.len() != 64 || !sha.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err("Invalid source digest".to_owned());
    }
    if let Some(kind) = value.get("kind")
        && !kind.is_string()
    {
        return Err("Invalid source kind".to_owned());
    }
    Ok(())
}

fn supports(value: &Value) -> VResult {
    let Value::Array(items) = value else {
        return Err("Invalid support files".to_owned());
    };
    if items.len() > 10000 {
        return Err("Invalid support files".to_owned());
    }
    for item in items {
        source(item)?;
    }
    Ok(())
}

pub fn record_exact(value: &Value, required: &[&str], optional: &[&str]) -> VResult {
    let Value::Object(map) = value else {
        return Err("Runtime contract expects object".to_owned());
    };
    for key in required {
        if !map.contains_key(*key) {
            return Err("Runtime contract has missing or unknown fields".to_owned());
        }
    }
    for key in map.keys() {
        if !required.contains(&key.as_str()) && !optional.contains(&key.as_str()) {
            return Err("Runtime contract has missing or unknown fields".to_owned());
        }
    }
    Ok(())
}

const RUNTIME_ID_OK: fn(&str) -> bool = |id| {
    let mut chars = id.chars();
    match chars.next() {
        Some(c) if c.is_ascii_alphanumeric() => {}
        _ => return false,
    }
    id.chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '/' | '-'))
};

/// Template identity: 1–256 chars, leading alpha, then the word
/// charset; single ASCII spaces separate alias words. The JS
/// prototype-pollution names are refused too.
fn template_identity_ok(id: &str) -> bool {
    let len_ok = !id.is_empty() && id.len() <= 256;
    let charset_ok = {
        let mut chars = id.chars();
        matches!(chars.next(), Some(c) if c.is_ascii_alphabetic())
            && id.chars().all(|c| {
                c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | ':' | '/' | '-') || c == ' '
            })
    };
    // No leading/trailing or doubled spaces (single spaces between words).
    let spacing_ok = !id.starts_with(' ') && !id.ends_with(' ') && !id.contains("  ");
    len_ok && charset_ok && spacing_ok && !matches!(id, "__proto__" | "constructor" | "prototype")
}

/// `validateSelection` — the selection's closed schema.
pub fn validate_selection(value: &Value) -> VResult {
    record_exact(
        value,
        &[
            "schema_version",
            "modules",
            "templates",
            "skills",
            "tools",
            "adapters",
            "limits",
        ],
        &["schemas"],
    )?;
    if value["schema_version"].as_str() != Some(SELECTION_SCHEMA) {
        return Err("Unsupported selection schema".to_owned());
    }
    for kind in ["modules", "templates", "skills", "tools", "adapters"] {
        ids(&value[kind])?;
    }
    if let Some(schemas) = value.get("schemas")
        && !schemas.is_null()
    {
        ids(schemas)?;
    }
    record_exact(&value["limits"], &["maxDepth", "maxNodes", "maxBytes"], &[])?;
    for (key, max) in [
        ("maxDepth", 64i64),
        ("maxNodes", 10000),
        ("maxBytes", 64 * 1024 * 1024),
    ] {
        let n = value["limits"][key].as_i64();
        match n {
            Some(n) if (1..=max).contains(&n) => {}
            _ => return Err(format!("Invalid limit {key}")),
        }
    }
    Ok(())
}

/// `validateCatalog` — the catalog's closed schema.
pub fn validate_catalog(value: &Value) -> VResult {
    record_exact(
        value,
        &[
            "schema_version",
            "modules",
            "templates",
            "skills",
            "tools",
            "adapters",
        ],
        &["schemas"],
    )?;
    if value["schema_version"].as_str() != Some(CATALOG_SCHEMA) {
        return Err("Unsupported catalog schema".to_owned());
    }
    if let Some(schemas) = value.get("schemas").filter(|v| !v.is_null()) {
        let Value::Array(items) = schemas else {
            return Err("Invalid catalog schemas".to_owned());
        };
        if items.len() > 10000 {
            return Err("Invalid catalog schemas".to_owned());
        }
        for schema in items {
            record_exact(
                schema,
                &["id", "version", "direction", "category"],
                &["source"],
            )?;
            text(&schema["id"])?;
            text(&schema["version"])?;
            if schema.get("source").is_some_and(|s| !s.is_null()) {
                source(&schema["source"])?;
            }
            if !matches!(
                schema["direction"].as_str(),
                Some("input") | Some("output") | Some("neutral")
            ) {
                return Err("Invalid schema direction".to_owned());
            }
            if !matches!(
                schema["category"].as_str(),
                Some("governance")
                    | Some("provenance")
                    | Some("proof")
                    | Some("frontier")
                    | Some("core32")
            ) {
                return Err("Invalid schema category".to_owned());
            }
        }
    }
    for kind in ["modules", "templates", "skills", "tools", "adapters"] {
        let Value::Array(entries) = &value[kind] else {
            return Err("Invalid catalog entries".to_owned());
        };
        if entries.len() > 10000 {
            return Err("Invalid catalog entries".to_owned());
        }
        let mut seen = std::collections::HashSet::new();
        for entry in entries {
            match kind {
                "modules" => {
                    record_exact(
                        entry,
                        &[
                            "id",
                            "version",
                            "source",
                            "foundation",
                            "requires",
                            "conflicts",
                            "children",
                            "tools",
                            "skills",
                            "templates",
                            "adapters",
                        ],
                        &["recurse", "interface"],
                    )?;
                    source(&entry["source"])?;
                    if !entry["foundation"].is_boolean() {
                        return Err("Invalid foundation".to_owned());
                    }
                    for field in [
                        "requires",
                        "conflicts",
                        "children",
                        "tools",
                        "skills",
                        "templates",
                        "adapters",
                    ] {
                        ids(&entry[field])?;
                    }
                    if let Some(recurse) = entry.get("recurse").filter(|r| !r.is_null()) {
                        record_exact(recurse, &["moduleId", "depth", "baseCaseModuleId"], &[])?;
                        text(&recurse["moduleId"])?;
                        text(&recurse["baseCaseModuleId"])?;
                        let depth = recurse["depth"].as_i64();
                        if !matches!(depth, Some(d) if (0..=64).contains(&d)) {
                            return Err("Invalid recursion depth".to_owned());
                        }
                    }
                }
                "tools" => {
                    record_exact(entry, &["id", "version", "description", "parameters"], &[])?;
                    text(&entry["description"])?;
                    let parameters = &entry["parameters"];
                    if !parameters.is_object() {
                        return Err("Invalid tool parameters".to_owned());
                    }
                    crate::canonical::canonical_json(parameters)?;
                }
                "templates" => {
                    record_exact(
                        entry,
                        &["id", "version", "source", "parameters"],
                        &["adapterId", "reference", "aliases"],
                    )?;
                    if let Some(aliases) = entry.get("aliases").filter(|a| !a.is_null()) {
                        ids(aliases)?;
                    }
                    source(&entry["source"])?;
                    let parameters = &entry["parameters"];
                    if parameters.is_array() {
                        ids(parameters)?;
                    }
                    // The reference's validateRuntimeTemplateParameters for
                    // object parameters: bounded field names/values.
                    if let Some(map) = parameters.as_object()
                        && map.len() > 4096
                    {
                        return Err("Invalid template parameters".to_owned());
                    }
                    if let Some(adapter) = entry.get("adapterId").filter(|a| !a.is_null()) {
                        text(adapter)?;
                    }
                }
                "skills" => {
                    record_exact(
                        entry,
                        &["id", "version", "category", "source", "support"],
                        &["requiresTools", "requiresAdapters", "reference"],
                    )?;
                    if let Some(v) = entry.get("requiresTools").filter(|v| !v.is_null()) {
                        ids(v)?;
                    }
                    if let Some(v) = entry.get("requiresAdapters").filter(|v| !v.is_null()) {
                        ids(v)?;
                    }
                    text(&entry["category"])?;
                    source(&entry["source"])?;
                    supports(&entry["support"])?;
                }
                _ => {
                    // adapters
                    record_exact(
                        entry,
                        &[
                            "id",
                            "version",
                            "source",
                            "support",
                            "hook",
                            "requiresTools",
                        ],
                        &[],
                    )?;
                    source(&entry["source"])?;
                    supports(&entry["support"])?;
                    ids(&entry["requiresTools"])?;
                    if !matches!(
                        entry["hook"].as_str(),
                        Some("input") | Some("request") | Some("tool")
                    ) {
                        return Err("Invalid adapter hook".to_owned());
                    }
                }
            }
            text(&entry["id"])?;
            text(&entry["version"])?;
            let id = entry["id"].as_str().unwrap_or("");
            let id_ok = if kind == "templates" {
                template_identity_ok(id)
            } else {
                RUNTIME_ID_OK(id)
            };
            if !id_ok {
                return Err("Invalid runtime id".to_owned());
            }
            if !seen.insert(id.to_owned()) {
                return Err("Duplicate catalog id".to_owned());
            }
        }
    }
    Ok(())
}
