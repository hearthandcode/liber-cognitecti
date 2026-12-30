//! Bundle validation — the compiled bundle's own contract.
//!
//! Port of `validateRuntimeBundle` from `compiler.ts`: the closed
//! field schema, the digest check over the body, snapshot-corruption
//! detection (base64 round trip + digest + duplicate paths), the
//! bound-file checks for templates/skills/adapters, catalog
//! reconstruction, and the semantic rebuild — recompiling the
//! snapshot's own catalog must reproduce the bundle byte-for-byte.

use crate::canonical::{canonical_json, sha256_hex, sha256_str};
use crate::compiler::compile_with_reader;
use crate::contracts::{BUNDLE_SCHEMA, SourceFile};
use crate::validate::{record_exact, text_valid};
use base64::Engine as _;
use serde_json::{Map, Value, json};

pub fn validate_runtime_bundle(value: &Value) -> Result<(), String> {
    record_exact(
        value,
        &[
            "schema_version",
            "digest",
            "selection",
            "moduleOrder",
            "modules",
            "systemPrompt",
            "tools",
            "templates",
            "skills",
            "adapters",
            "files",
        ],
        &["budget", "schemas"],
    )?;
    let digest = value["digest"].as_str().unwrap_or("");
    if value["schema_version"].as_str() != Some(BUNDLE_SCHEMA)
        || digest.len() != 64
        || !digest.chars().all(|c| c.is_ascii_hexdigit())
    {
        return Err("Unsupported bundle schema/digest".to_owned());
    }
    crate::validate::validate_selection(&value["selection"])?;
    ids_no_dup(&value["moduleOrder"])?;
    let max_bytes = value["selection"]["limits"]["maxBytes"]
        .as_i64()
        .unwrap_or(0);
    let prompt = value["systemPrompt"].as_str().unwrap_or("");
    if prompt.len() as i64 > max_bytes {
        return Err("Invalid prompt".to_owned());
    }
    // The digest over the body without the digest field.
    let mut body = value.clone();
    if let Value::Object(map) = &mut body {
        map.remove("digest");
    }
    if sha256_str(&canonical_json(&body)?) != digest {
        return Err("Bundle digest mismatch".to_owned());
    }

    // Snapshot files: shape, corruption, duplicates, budget.
    let Value::Array(files_arr) = &value["files"] else {
        return Err("Invalid snapshot files".to_owned());
    };
    if files_arr.len() > 10000 {
        return Err("Invalid snapshot files".to_owned());
    }
    let mut files: std::collections::HashMap<String, (String, String)> =
        std::collections::HashMap::new();
    let mut total_bytes: i64 = 0;
    for candidate in files_arr {
        record_exact(candidate, &["path", "sha256", "base64"], &[])?;
        let path = candidate["path"].as_str().unwrap_or("");
        let sha = candidate["sha256"].as_str().unwrap_or("");
        let b64 = candidate["base64"]
            .as_str()
            .ok_or("Invalid snapshot bytes")?;
        crate::validate::safe_path(path)?;
        if sha.len() != 64 || !sha.chars().all(|c| c.is_ascii_hexdigit()) {
            return Err("Invalid source digest".to_owned());
        }
        let raw = base64::engine::general_purpose::STANDARD
            .decode(b64)
            .map_err(|_| "Snapshot corruption".to_owned())?;
        let round_trip = base64::engine::general_purpose::STANDARD.encode(&raw) == b64;
        if !round_trip || sha256_hex(&raw) != sha || files.contains_key(path) {
            return Err("Snapshot corruption".to_owned());
        }
        total_bytes += raw.len() as i64;
        files.insert(path.to_owned(), (sha.to_owned(), b64.to_owned()));
    }
    if total_bytes > max_bytes {
        return Err("Snapshot exceeds budget".to_owned());
    }

    // Templates / skills / adapters: shape + catalog revalidation + binding.
    for kind in ["templates", "skills", "adapters"] {
        let Value::Array(entries) = &value[kind] else {
            return Err("Invalid bundle entries".to_owned());
        };
        if entries.len() > 10000 {
            return Err("Invalid bundle entries".to_owned());
        }
        for entry in entries {
            let (fields, optional): (&[&str], &[&str]) = match kind {
                "templates" => (
                    &["id", "version", "source", "parameters"],
                    &["adapterId", "reference", "aliases"],
                ),
                "skills" => (
                    &["id", "version", "category", "source", "support"],
                    &["requiresTools", "requiresAdapters", "reference"],
                ),
                _ => (
                    &[
                        "id",
                        "version",
                        "source",
                        "support",
                        "hook",
                        "requiresTools",
                    ],
                    &[],
                ),
            };
            record_exact(entry, fields, optional)?;
            // The wrapper catalog the reference builds for revalidation.
            let mut stripped = Map::new();
            for field in fields {
                stripped.insert((*field).to_owned(), entry[*field].clone());
            }
            if let Value::Object(map) = entry {
                for field in optional {
                    if let Some(v) = map.get(*field)
                        && !v.is_null()
                    {
                        stripped.insert(field.to_string(), v.clone());
                    }
                }
            }
            let catalog = json!({
                "schema_version": crate::contracts::CATALOG_SCHEMA,
                "modules": [], "tools": [], "templates": [], "skills": [], "adapters": [],
                kind: [Value::Object(stripped)],
            });
            crate::validate::validate_catalog(&catalog)?;
            if let Some(aliases) = entry.get("aliases").filter(|a| !a.is_null()) {
                ids_no_dup(aliases)?;
            }
            let binding_sha = entry["source"]["sha256"].as_str().unwrap_or("");
            if let Some(reference) = entry.get("reference").filter(|r| !r.is_null()) {
                record_exact(reference, &["locator", "sha256"], &[])?;
                text_valid(reference["locator"].as_str().unwrap_or(""))?;
                if reference["sha256"].as_str() != Some(binding_sha) {
                    return Err("Reference digest mismatch".to_owned());
                }
                continue;
            }
            let mut bindings: Vec<&Value> = vec![&entry["source"]];
            if kind != "templates"
                && let Value::Array(support) = &entry["support"]
            {
                bindings.extend(support.iter());
            }
            for item in bindings {
                let path = item["path"].as_str().unwrap_or("");
                let sha = item["sha256"].as_str().unwrap_or("");
                match files.get(path) {
                    Some((file_sha, _)) if file_sha == sha => {}
                    _ => return Err("Unbound snapshot".to_owned()),
                }
            }
        }
    }

    // The reconstructed catalog over everything in the bundle.
    let mut reconstructed = Map::new();
    reconstructed.insert(
        "schema_version".to_owned(),
        json!(crate::contracts::CATALOG_SCHEMA),
    );
    reconstructed.insert("modules".to_owned(), value["modules"].clone());
    reconstructed.insert(
        "schemas".to_owned(),
        value.get("schemas").cloned().unwrap_or_else(|| json!([])),
    );
    reconstructed.insert("tools".to_owned(), value["tools"].clone());
    reconstructed.insert("templates".to_owned(), value["templates"].clone());
    reconstructed.insert("skills".to_owned(), value["skills"].clone());
    reconstructed.insert("adapters".to_owned(), value["adapters"].clone());
    let reconstructed = Value::Object(reconstructed);
    crate::validate::validate_catalog(&reconstructed)?;

    // Self-healing validation: skip modules absent from the file map.
    let available_modules: Vec<Value> = reconstructed["modules"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter(|module| {
            let path = module["source"]["path"].as_str().unwrap_or("");
            let sha = module["source"]["sha256"].as_str().unwrap_or("");
            files.get(path).is_some_and(|(file_sha, _)| file_sha == sha)
        })
        .collect();
    let filtered = {
        let mut v = reconstructed.clone();
        v["modules"] = Value::Array(available_modules);
        v
    };
    let rebuilt = compile_with_reader(&filtered, &value["selection"], &|binding| {
        let file = files
            .get(&binding.path)
            .ok_or("Missing module snapshot".to_owned())?;
        if file.0 != binding.sha256 {
            return Err("Missing module snapshot".to_owned());
        }
        base64::engine::general_purpose::STANDARD
            .decode(&file.1)
            .map_err(|_| "Snapshot corruption".to_owned())
    })?;

    // The rebuild must reproduce the bundle semantically: body plus
    // optional budget plus the digest.
    let mut rebuilt_body = rebuilt.value.clone();
    if let Value::Object(map) = &mut rebuilt_body {
        map.remove("digest");
    }
    let budget = value.get("budget").filter(|b| !b.is_null());
    if let Some(budget) = budget {
        validate_budget_measurement(budget)?;
        rebuilt_body["budget"] = budget.clone();
    }
    let rebuilt_digest = sha256_str(&canonical_json(&rebuilt_body)?);
    let mut expected = rebuilt_body;
    expected["digest"] = json!(rebuilt_digest);
    if canonical_json(&expected)? != canonical_json(value)? {
        return Err("Runtime bundle semantic mismatch".to_owned());
    }
    Ok(())
}

fn ids_no_dup(value: &Value) -> Result<(), String> {
    let Value::Array(items) = value else {
        return Err("Runtime contract expects bounded list".to_owned());
    };
    if items.len() > 10000 {
        return Err("Runtime contract expects bounded list".to_owned());
    }
    let mut seen = std::collections::HashSet::new();
    for id in items {
        text_valid(id.as_str().unwrap_or(""))?;
        if !seen.insert(id.as_str().unwrap_or("").to_owned()) {
            return Err("Duplicate runtime reference".to_owned());
        }
    }
    Ok(())
}

pub fn validate_budget_measurement(value: &Value) -> Result<(), String> {
    record_exact(
        value,
        &[
            "tokenizerId",
            "tokenizerRevision",
            "ceiling",
            "outputReserve",
            "assembledTokens",
            "items",
            "requestDigest",
        ],
        &["target"],
    )?;
    if let Some(target) = value.get("target").filter(|t| !t.is_null()) {
        record_exact(target, &["provider", "model", "serializerRevision"], &[])?;
        for key in ["provider", "model", "serializerRevision"] {
            text_valid(target[key].as_str().unwrap_or(""))?;
        }
    }
    text_valid(value["tokenizerId"].as_str().unwrap_or(""))?;
    text_valid(value["tokenizerRevision"].as_str().unwrap_or(""))?;
    let ceiling = value["ceiling"].as_i64();
    let reserve = value["outputReserve"].as_i64();
    let assembled = value["assembledTokens"].as_i64();
    match (ceiling, reserve, assembled) {
        (Some(c), Some(r), Some(a)) if c >= 1 && r >= 0 && a >= 0 => {
            if r > 32768 || c > 32768 + r || a > 32768 || a + r > c {
                return Err("Measured runtime budget exceeded".to_owned());
            }
        }
        _ => return Err("Invalid measured token budget".to_owned()),
    }
    let request_digest = value["requestDigest"].as_str().unwrap_or("");
    if request_digest.len() != 64 || !request_digest.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err("Invalid measurement request digest".to_owned());
    }
    let Value::Array(items) = &value["items"] else {
        return Err("Invalid measurement items".to_owned());
    };
    if items.len() > 50000 {
        return Err("Invalid measurement items".to_owned());
    }
    let mut seen = std::collections::HashSet::new();
    for item in items {
        record_exact(item, &["id", "tokens"], &[])?;
        text_valid(item["id"].as_str().unwrap_or(""))?;
        if !seen.insert(item["id"].as_str().unwrap_or("").to_owned())
            || item["tokens"].as_i64().is_none_or(|t| t < 0)
        {
            return Err("Invalid item measurement".to_owned());
        }
    }
    Ok(())
}

/// SourceFile from JSON for the store.
///
/// The store's snapshot boundary carries only `path`/`sha256` — `kind` is a
/// source-level role tag and is intentionally dropped here (not re-read).
pub fn source_from_json(value: &Value) -> Result<SourceFile, String> {
    let path = value["path"].as_str().ok_or("Invalid source")?;
    let sha = value["sha256"].as_str().ok_or("Invalid source")?;
    crate::validate::safe_path(path)?;
    Ok(SourceFile {
        path: path.to_owned(),
        sha256: sha.to_owned(),
        kind: None,
    })
}
