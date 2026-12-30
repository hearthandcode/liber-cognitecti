//! Canonical JSON and digests.
//!
//! Port of `compiler.ts`'s `canonicalJson`/`sha256`: objects serialize
//! with sorted keys, `undefined` fields are omitted, arrays keep
//! order, and the whole walk carries a structural budget so a
//! pathological value cannot hang the serializer. The output is the
//! digest basis for catalogs, selections, records, and bundles.

use serde_json::Value;
use sha2::{Digest as _, Sha256};

const MAX_NODES: usize = 1_000_000;
const MAX_DEPTH: usize = 128;

/// Deterministic JSON: sorted object keys, no whitespace, structural
/// budget enforced. Errors on non-JSON values (NaN etc. cannot occur
/// through serde_json).
pub fn canonical_json(value: &Value) -> Result<String, String> {
    let mut nodes = 0usize;
    walk(value, 0, &mut nodes)
}

fn walk(item: &Value, depth: usize, nodes: &mut usize) -> Result<String, String> {
    if depth > MAX_DEPTH {
        return Err("Runtime JSON structural budget exceeded".to_owned());
    }
    *nodes += 1;
    if *nodes > MAX_NODES {
        return Err("Runtime JSON structural budget exceeded".to_owned());
    }
    match item {
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => {
            Ok(serde_json::to_string(item).expect("scalar JSON is always serializable"))
        }
        Value::Array(items) => {
            let parts: Vec<String> = items
                .iter()
                .map(|child| walk(child, depth + 1, nodes))
                .collect::<Result<_, _>>()?;
            Ok(format!("[{}]", parts.join(",")))
        }
        Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            let parts: Vec<String> = keys
                .into_iter()
                .map(|key| {
                    let child = &map[key];
                    // serde_json has no undefined; null fields serialize,
                    // matching the reference's JSON.parse(canonicalJson(x))
                    // round trip.
                    let body: String = walk(child, depth + 1, nodes)?;
                    let key_json = serde_json::to_string(key).expect("string key serializes");
                    Result::<String, String>::Ok(format!("{key_json}:{body}"))
                })
                .collect::<Result<Vec<_>, _>>()?;
            Ok(format!("{{{}}}", parts.join(",")))
        }
    }
}

/// Hex sha256 of a byte slice.
pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Hex sha256 of a string's UTF-8 bytes.
pub fn sha256_str(text: &str) -> String {
    sha256_hex(text.as_bytes())
}
