//! Module interface validation — the composition contract.
//!
//! Port of `module-interfaces.ts`. Validates the existing resolved
//! closure: named references never add modules or assets. Cardinality
//! counts unique declared bindings, not dynamic recursion instances.

use crate::contracts::{RuntimeModule, SourceFile};
use serde_json::Value;

fn fail(code: &str) -> String {
    format!("Runtime module interface {code}")
}

fn field<'v>(entry: &'v Value, key: &str) -> Result<&'v Value, String> {
    entry.get(key).ok_or_else(|| fail("invalid fields"))
}

fn name_ok(value: &str) -> bool {
    let mut chars = value.chars();
    matches!(chars.next(), Some(c) if c.is_ascii_alphanumeric())
        && value.len() <= 256
        && value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '/' | '-'))
}

/// The contract reference: {id, version, source} with the same
/// SourceFile validation the compiler applies.
fn contract_ok(
    value: &Value,
    bind: &mut dyn FnMut(&SourceFile) -> Result<(), String>,
) -> Result<(), String> {
    let keys: Vec<&str> = value
        .as_object()
        .map(|m| m.keys().map(String::as_str).collect())
        .unwrap_or_default();
    let mut sorted = keys.clone();
    sorted.sort_unstable();
    if sorted != ["id", "source", "version"] {
        return Err(fail("invalid fields"));
    }
    for key in ["id", "version"] {
        field(value, key)?
            .as_str()
            .filter(|s| name_ok(s))
            .ok_or_else(|| fail("invalid identity"))?;
    }
    let source_value = field(value, "source")?;
    let source_keys: Vec<&str> = source_value
        .as_object()
        .map(|m| m.keys().map(String::as_str).collect())
        .unwrap_or_default();
    let mut source_sorted = source_keys.clone();
    source_sorted.sort_unstable();
    if source_sorted != ["path", "sha256"] {
        return Err(fail("invalid fields"));
    }
    let binding = serde_json::from_value::<SourceFile>(source_value.clone())
        .map_err(|_| fail("invalid source"))?;
    crate::validate::safe_path(&binding.path)?;
    bind(&binding)
}

fn same_contract(left: &Value, right: &Value) -> bool {
    left.get("id") == right.get("id")
        && left.get("version") == right.get("version")
        && left.get("source") == right.get("source")
}

/// `validateRuntimeModuleComposition` — imports must resolve to
/// selected providers' exports with nominal-matching contracts;
/// extends must hit declared extension points within cardinality.
pub fn validate_runtime_module_composition(
    modules: &[&RuntimeModule],
    bind: &mut dyn FnMut(&SourceFile) -> Result<(), String>,
) -> Result<(), String> {
    let selected: std::collections::HashMap<&str, &RuntimeModule> =
        modules.iter().map(|m| (m.id.as_str(), *m)).collect();
    // counts: (target module, extension point name) -> bindings
    let mut counts: std::collections::HashMap<(&str, &str), i64> = std::collections::HashMap::new();

    let provider = |consumer: &RuntimeModule, id: &str| -> Result<&RuntimeModule, String> {
        let target = selected
            .get(id)
            .copied()
            .ok_or_else(|| fail("provider not selected"))?;
        if !consumer.requires.iter().any(|r| r == id) {
            return Err(fail("provider not explicitly required"));
        }
        if target.interface.is_none() {
            return Err(fail("provider is legacy opaque"));
        }
        Ok(target)
    };

    for module in modules {
        let Some(descriptor) = &module.interface else {
            continue;
        };
        for kind in ["exports", "imports", "extensionPoints", "extends"] {
            let entries = field(descriptor, kind)?
                .as_array()
                .ok_or_else(|| fail("list budget"))?;
            if entries.len() > 1024 {
                return Err(fail("list budget"));
            }
            let mut seen: std::collections::HashSet<&str> = std::collections::HashSet::new();
            for entry in entries {
                let keys: Vec<String> = entry
                    .as_object()
                    .map(|m| m.keys().cloned().collect())
                    .unwrap_or_default();
                let expected: &[&str] = match kind {
                    "exports" => &["contract", "name"],
                    "imports" => &["contract", "from", "name"],
                    "extends" => &["contract", "name", "target"],
                    _ => &["contract", "max", "min", "name"],
                };
                let mut sorted_keys = keys.clone();
                sorted_keys.sort();
                let mut expected_sorted = expected.to_vec();
                expected_sorted.sort_unstable();
                let expected_owned: Vec<String> =
                    expected_sorted.iter().map(|s| s.to_string()).collect();
                if sorted_keys != expected_owned {
                    return Err(fail("invalid fields"));
                }
                let name_value = field(entry, "name")?
                    .as_str()
                    .filter(|s| name_ok(s))
                    .ok_or_else(|| fail("invalid identity"))?;
                if !seen.insert(name_value) {
                    return Err(fail("duplicate port name"));
                }
                contract_ok(field(entry, "contract")?, bind)?;
                if kind == "imports" || kind == "extends" {
                    let from = field(entry, if kind == "imports" { "from" } else { "target" })?;
                    let from_keys: Vec<String> = from
                        .as_object()
                        .map(|m| m.keys().cloned().collect())
                        .unwrap_or_default();
                    let want: Vec<String> = if kind == "imports" {
                        vec!["moduleId".to_owned(), "port".to_owned()]
                    } else {
                        vec!["extensionPoint".to_owned(), "moduleId".to_owned()]
                    };
                    let mut sorted_from = from_keys.clone();
                    sorted_from.sort();
                    if sorted_from != want {
                        return Err(fail("invalid fields"));
                    }
                    for key in [
                        "moduleId",
                        if kind == "imports" {
                            "port"
                        } else {
                            "extensionPoint"
                        },
                    ] {
                        from.get(key)
                            .and_then(Value::as_str)
                            .filter(|s| name_ok(s))
                            .ok_or_else(|| fail("invalid identity"))?;
                    }
                }
                if kind == "extensionPoints" {
                    let min = field(entry, "min")?.as_i64();
                    let max = field(entry, "max")?.as_i64();
                    match (min, max) {
                        (Some(min), Some(max)) if min >= 0 && max >= min && max <= 1024 => {}
                        _ => return Err(fail("invalid cardinality")),
                    }
                }
            }
        }
        // Imports must resolve against providers' exports.
        for input in field(descriptor, "imports")?
            .as_array()
            .map(|a| a.as_slice())
            .unwrap_or(&[])
        {
            let from = field(input, "from")?;
            let module_id = field(from, "moduleId")?.as_str().unwrap_or("");
            let port = field(from, "port")?.as_str().unwrap_or("");
            let target = provider(module, module_id)?;
            let descriptor = target.interface.as_ref().unwrap();
            let output = field(descriptor, "exports")?
                .as_array()
                .map(|a| a.as_slice())
                .unwrap_or(&[])
                .iter()
                .find(|e| e.get("name").and_then(Value::as_str) == Some(port));
            let Some(output) = output else {
                return Err(fail("export missing"));
            };
            if !same_contract(field(input, "contract")?, field(output, "contract")?) {
                return Err(fail("nominal contract mismatch"));
            }
        }
        // Extends must hit declared extension points; count bindings.
        for extension in field(descriptor, "extends")?
            .as_array()
            .map(|a| a.as_slice())
            .unwrap_or(&[])
        {
            let target_ref = field(extension, "target")?;
            let module_id = field(target_ref, "moduleId")?.as_str().unwrap_or("");
            let point_name = field(target_ref, "extensionPoint")?.as_str().unwrap_or("");
            let target = provider(module, module_id)?;
            let descriptor = target.interface.as_ref().unwrap();
            let point = field(descriptor, "extensionPoints")?
                .as_array()
                .map(|a| a.as_slice())
                .unwrap_or(&[])
                .iter()
                .find(|e| e.get("name").and_then(Value::as_str) == Some(point_name));
            let Some(point) = point else {
                return Err(fail("extension point missing"));
            };
            if !same_contract(field(extension, "contract")?, field(point, "contract")?) {
                return Err(fail("nominal contract mismatch"));
            }
            *counts.entry((module_id, point_name)).or_insert(0) += 1;
        }
    }
    // Cardinality: every declared extension point's binding count within [min, max].
    for module in modules {
        if let Some(descriptor) = &module.interface {
            for point in field(descriptor, "extensionPoints")?
                .as_array()
                .map(|a| a.as_slice())
                .unwrap_or(&[])
            {
                let point_name = field(point, "name")?.as_str().unwrap_or("");
                let key = (module.id.as_str(), point_name);
                let n = counts.get(&key).copied().unwrap_or(0);
                let min = field(point, "min")?.as_i64().unwrap_or(0);
                let max = field(point, "max")?.as_i64().unwrap_or(0);
                if !(min..=max).contains(&n) {
                    return Err(fail("extension cardinality mismatch"));
                }
            }
        }
    }
    Ok(())
}
