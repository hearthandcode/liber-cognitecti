//! The runtime bundle compiler.
//!
//! Port of `compileRuntimeBundle`/`compileWithReader` from
//! `compiler.ts`. Pure: reads admitted source bytes through a caller
//! seam, never writes, imports, or executes. Recursive nodes expand a
//! finite dependency closure; shared modules render once; selection
//! order is semantic and dependency-first traversal preserves it
//! deterministically.
//!
//! Key semantics preserved from the reference:
//!
//! - **Strict pin validation** — a digest mismatch means the source
//!   changed after discovery (or was tampered with); compilation
//!   fails rather than silently re-pinning.
//! - **Self-healing** — modules, templates, and skills absent from
//!   the catalog are skipped, not fatal; tools and adapters remain
//!   strict because they are executable capability boundaries.
//! - **Selection-order composition** — selection order governs; foundation
//!   is an inclusion guarantee (absent foundations append, sorted).
//!   dependencies always render before their consumers.
//! - **The skills index** — compact category-grouped prompt section
//!   instead of one line per skill.
//! - **Legacy byte-compatibility** — the schemas projection is
//!   emitted only when interface schemas are actually bound.

use crate::canonical::{canonical_json, sha256_hex, sha256_str};
use crate::contracts::{
    BUNDLE_SCHEMA, RuntimeAdapter, RuntimeCatalog, RuntimeModule, RuntimeSkill, RuntimeTemplate,
    RuntimeTool, SelectionLimits, SourceFile,
};
use crate::module_interfaces::validate_runtime_module_composition;
use crate::validate::{validate_catalog, validate_selection};
use base64::Engine as _;
use serde_json::{Map, Value, json};

/// A file admitted into the snapshot: the pin plus its bytes.
#[derive(Debug, Clone, PartialEq)]
pub struct SnapshotFile {
    pub path: String,
    pub sha256: String,
    pub base64: String,
}

impl SnapshotFile {
    fn to_json(&self) -> Value {
        json!({ "path": self.path, "sha256": self.sha256, "base64": self.base64 })
    }
    pub fn bytes(&self) -> Vec<u8> {
        base64::engine::general_purpose::STANDARD
            .decode(&self.base64)
            .expect("snapshot base64 is always valid")
    }
}

/// The compiled bundle as raw JSON — the canonical wire shape, whose
/// `digest` is the sha256 of the canonical serialization of the body
/// without the digest field.
#[derive(Debug, Clone)]
pub struct CompiledRuntimeBundle {
    pub value: Value,
}

impl CompiledRuntimeBundle {
    pub fn digest(&self) -> &str {
        self.value["digest"].as_str().unwrap_or("")
    }
    pub fn system_prompt(&self) -> &str {
        self.value["systemPrompt"].as_str().unwrap_or("")
    }
    pub fn module_order(&self) -> Vec<&str> {
        self.value["moduleOrder"]
            .as_array()
            .map(|a| a.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default()
    }
}

/// Strip every `<!-- … -->` HTML-style comment, mirroring the reference
/// lean-render regex `/<!--\[\s\S]*?-->\n?/g`: non-greedy scan (shortest
/// span to the first `-->`), multi-line bodies included, and each removed
/// comment consumes one immediately following newline when present.
fn strip_html_comments(content: &str) -> String {
    let mut out = String::with_capacity(content.len());
    let bytes = content.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i..].starts_with(b"<!--")
            && let Some(end) = content[i + 4..].find("-->")
        {
            let after = i + 4 + end + 3;
            // The removed span consumes one trailing newline when present.
            let after = if bytes.get(after) == Some(&b'\n') {
                after + 1
            } else if bytes[after..].starts_with(b"\r\n") {
                after + 2
            } else {
                after
            };
            i = after;
            continue;
        }
        // Copy one UTF-8 scalar verbatim.
        let mut step = 1usize;
        while i + step < bytes.len() && (bytes[i + step] & 0xC0) == 0x80 {
            step += 1;
        }
        out.push_str(&content[i..i + step]);
        i += step;
    }
    out
}

/// Collapse runs of three or more newlines to exactly two, mirroring
/// `replace(/\n{3,}/g, "\n\n")` in the reference lean render.
fn collapse_newlines(content: &str) -> String {
    let mut out = String::with_capacity(content.len());
    let mut run = 0usize;
    for ch in content.chars() {
        if ch == '\n' {
            run += 1;
            if run <= 2 {
                out.push(ch);
            }
        } else {
            run = 0;
            out.push(ch);
        }
    }
    out
}

fn list_has(list: &[String], id: &str) -> bool {
    list.iter().any(|x| x == id)
}

fn list_add(list: &mut Vec<String>, id: &str) {
    if !list_has(list, id) {
        list.push(id.to_owned());
    }
}

/// The reader seam: given a source binding, produce its bytes. The
/// real filesystem version resolves within a root and refuses
/// escapes; tests read from the vendored fixture tree.
pub type SourceReader<'a> = dyn Fn(&SourceFile) -> Result<Vec<u8>, String> + 'a;

/// Compile against a real source root. The reader resolves each
/// binding's path under `root`, refuses escapes and oversized files,
/// and returns the bytes.
pub fn compile(
    catalog: &RuntimeCatalog,
    selection: &crate::contracts::RuntimeSelection,
    source_root: &std::path::Path,
) -> Result<CompiledRuntimeBundle, String> {
    let root = source_root
        .canonicalize()
        .map_err(|e| format!("source root: {e}"))?;
    let catalog_value = serde_json::to_value(catalog).map_err(|e| e.to_string())?;
    let selection_value = serde_json::to_value(selection).map_err(|e| e.to_string())?;
    compile_with_reader(&catalog_value, &selection_value, &|binding| {
        let target = root.join(&binding.path);
        let rel = target
            .strip_prefix(&root)
            .map_err(|_| "Source escapes root".to_owned())?;
        if rel
            .components()
            .any(|c| c == std::path::Component::ParentDir)
        {
            return Err("Source escapes root".to_owned());
        }
        let meta =
            std::fs::metadata(&target).map_err(|_| format!("source missing: {}", binding.path))?;
        let limits: SelectionLimits =
            serde_json::from_value(selection_value["limits"].clone()).map_err(|e| e.to_string())?;
        if meta.len() > limits.max_bytes as u64 {
            return Err("Runtime byte budget exceeded".to_owned());
        }
        std::fs::read(&target).map_err(|e| format!("source read {}: {e}", binding.path))
    })
}

/// The pure compiler core. `read_source` supplies bytes; everything
/// else is deterministic.
pub fn compile_with_reader(
    catalog_value: &Value,
    selection_value: &Value,
    read_source: &SourceReader<'_>,
) -> Result<CompiledRuntimeBundle, String> {
    validate_catalog(catalog_value)?;
    validate_selection(selection_value)?;
    let catalog: RuntimeCatalog =
        serde_json::from_value(catalog_value.clone()).map_err(|e| format!("catalog: {e}"))?;
    let selection: crate::contracts::RuntimeSelection =
        serde_json::from_value(selection_value.clone()).map_err(|e| format!("selection: {e}"))?;
    let limits = selection.limits;

    // The snapshot: path -> file, with byte budget.
    let mut files: std::collections::HashMap<String, SnapshotFile> =
        std::collections::HashMap::new();
    let mut total_bytes: i64 = 0;
    let mut snapshot = |binding: &SourceFile| -> Result<SnapshotFile, String> {
        crate::validate::safe_path(&binding.path)?;
        if !files.contains_key(&binding.path) && files.len() >= 10000 {
            return Err("Runtime snapshot file budget exceeded".to_owned());
        }
        let raw = read_source(binding)?;
        let actual = sha256_hex(&raw);
        // Strict pin validation — never silently re-pin.
        if actual != binding.sha256 {
            return Err("Source digest mismatch".to_owned());
        }
        if let Some(old) = files.get(&binding.path) {
            if old.sha256 != binding.sha256 {
                return Err("Conflicting file bindings".to_owned());
            }
            return Ok(old.clone());
        }
        total_bytes += raw.len() as i64;
        if total_bytes > limits.max_bytes {
            return Err("Runtime byte budget exceeded".to_owned());
        }
        let result = SnapshotFile {
            path: binding.path.clone(),
            sha256: binding.sha256.clone(),
            base64: base64::engine::general_purpose::STANDARD.encode(&raw),
        };
        files.insert(binding.path.clone(), result.clone());
        Ok(result)
    };

    let module_map: std::collections::HashMap<&str, &RuntimeModule> =
        catalog.modules.iter().map(|m| (m.id.as_str(), m)).collect();
    let template_map: std::collections::HashMap<&str, &RuntimeTemplate> = catalog
        .templates
        .iter()
        .map(|t| (t.id.as_str(), t))
        .collect();
    let skill_map: std::collections::HashMap<&str, &RuntimeSkill> =
        catalog.skills.iter().map(|s| (s.id.as_str(), s)).collect();
    let tool_map: std::collections::HashMap<&str, &RuntimeTool> =
        catalog.tools.iter().map(|t| (t.id.as_str(), t)).collect();
    let adapter_map: std::collections::HashMap<&str, &RuntimeAdapter> = catalog
        .adapters
        .iter()
        .map(|a| (a.id.as_str(), a))
        .collect();

    let schema_ids: Vec<String> = selection.schemas.clone().unwrap_or_default();
    for id in &schema_ids {
        if !matches!(
            id.as_str(),
            "governance-record"
                | "provenance-record"
                | "frontier-engineering-32"
                | "proof-workflow"
                | "ledger-edge"
                | "core32-input"
                | "core32-output"
        ) {
            return Err(format!("Unknown schema: {id}"));
        }
    }

    let mut chosen_modules: Vec<String> = selection.modules.clone();
    let mut chosen_templates: Vec<String> = selection.templates.clone();
    let mut chosen_skills: Vec<String> = selection.skills.clone();
    let mut chosen_tools: Vec<String> = selection.tools.clone();
    let mut chosen_adapters: Vec<String> = selection.adapters.clone();
    // get(): self-healing for modules/templates/skills, strict for
    // tools/adapters (executable capability boundaries).
    let check_present = |kind: &str, id: &str| -> Result<(), String> {
        let present = match kind {
            "tools" => tool_map.contains_key(id),
            "adapters" => adapter_map.contains_key(id),
            _ => true,
        };
        if !present {
            return Err(format!("Unknown {kind}: {id}"));
        }
        Ok(())
    };

    let mut order: Vec<String> = Vec::new();
    let mut prompt: Vec<String> = Vec::new();
    let mut nodes: i64 = 0;

    // The visit state: done set for rendered modules, stack for cycle
    // detection. Recursion is bounded by the selection's depth/node
    // limits; an explicit work stack avoids Rust stack overflow on
    // deep chains (the reference recurses, but the budgets are the
    // semantic bound).
    #[allow(clippy::too_many_arguments)]
    fn visit(
        id: &str,
        depth: i64,
        stack: &[String],
        recursive_budget: Option<i64>,
        _catalog: &RuntimeCatalog,
        module_map: &std::collections::HashMap<&str, &RuntimeModule>,
        limits: SelectionLimits,
        nodes: &mut i64,
        order: &mut Vec<String>,
        prompt: &mut Vec<String>,
        done: &mut std::collections::HashSet<String>,
        chosen_modules: &mut Vec<String>,
        chosen_templates: &mut Vec<String>,
        chosen_skills: &mut Vec<String>,
        chosen_tools: &mut Vec<String>,
        chosen_adapters: &mut Vec<String>,
        check_present: &dyn Fn(&str, &str) -> Result<(), String>,
        snapshot: &mut dyn FnMut(&SourceFile) -> Result<SnapshotFile, String>,
    ) -> Result<(), String> {
        if depth > limits.max_depth {
            *nodes += 1;
            return Err("Runtime expansion budget exceeded".to_owned());
        }
        *nodes += 1;
        if *nodes > limits.max_nodes {
            return Err("Runtime expansion budget exceeded".to_owned());
        }
        if stack.iter().any(|s| s == id) {
            let mut cycle = stack.to_vec();
            cycle.push(id.to_owned());
            return Err(format!("Dependency cycle: {}", cycle.join(" -> ")));
        }
        // Self-healing: skip modules absent from catalog.
        let Some(module) = module_map.get(id) else {
            return Ok(());
        };
        if !list_has(chosen_modules, id) {
            chosen_modules.push(id.to_owned());
        }
        let mut sorted_requires = module.requires.clone();
        sorted_requires.sort();
        for dependency in &sorted_requires {
            let mut new_stack = stack.to_vec();
            new_stack.push(id.to_owned());
            visit(
                dependency,
                depth + 1,
                &new_stack,
                None,
                _catalog,
                module_map,
                limits,
                nodes,
                order,
                prompt,
                done,
                chosen_modules,
                chosen_templates,
                chosen_skills,
                chosen_tools,
                chosen_adapters,
                check_present,
                snapshot,
            )?;
        }
        // Non-module dependencies: pulled into chosen (tools/adapters strict).
        for kind in ["templates", "skills", "tools", "adapters"] {
            let deps: &[String] = match kind {
                "templates" => &module.templates,
                "skills" => &module.skills,
                "tools" => &module.tools,
                _ => &module.adapters,
            };
            for dependency in deps {
                check_present(kind, dependency)?;
                match kind {
                    "templates" => list_add(chosen_templates, dependency),
                    "skills" => list_add(chosen_skills, dependency),
                    "tools" => list_add(chosen_tools, dependency),
                    _ => list_add(chosen_adapters, dependency),
                }
            }
        }
        if !done.contains(id) {
            done.insert(id.to_owned());
            order.push(id.to_owned());
            let file = snapshot(&module.source)?;
            let content = String::from_utf8(file.bytes())
                .map_err(|_| "Runtime source is not valid UTF-8".to_owned())?;
            // Lean runtime render (owner-adopted optimization 2026-11-28,
            // mirrors the reference compiler): the module's inline provenance
            // comments (RUNTIME-MODULE / source-leaf / condensed headers) are
            // audit metadata, not model-facing semantics. They stay in the
            // admitted snapshot with digests unchanged but are stripped from
            // the rendered systemPrompt. Rule: remove every <!-- … --> comment
            // (multi-line, non-greedy, plus one following newline), collapse
            // 3+ newlines to 2, then trim.
            let stripped = strip_html_comments(&content);
            let collapsed = collapse_newlines(&stripped);
            let section = collapsed.trim();
            prompt.push(format!(
                "<!-- RUNTIME-MODULE:{}:{} -->\n{section}",
                module.id, file.sha256
            ));
        }
        for child in &module.children {
            let mut new_stack = stack.to_vec();
            new_stack.push(id.to_owned());
            visit(
                child,
                depth + 1,
                &new_stack,
                None,
                _catalog,
                module_map,
                limits,
                nodes,
                order,
                prompt,
                done,
                chosen_modules,
                chosen_templates,
                chosen_skills,
                chosen_tools,
                chosen_adapters,
                check_present,
                snapshot,
            )?;
        }
        if let Some(recurse) = &module.recurse {
            let remaining = match recursive_budget {
                None => recurse.depth,
                Some(budget) => budget.min(recurse.depth),
            };
            let mut new_stack = stack.to_vec();
            new_stack.push(id.to_owned());
            if remaining == 0 {
                visit(
                    &recurse.base_case_module_id,
                    depth + 1,
                    &new_stack,
                    None,
                    _catalog,
                    module_map,
                    limits,
                    nodes,
                    order,
                    prompt,
                    done,
                    chosen_modules,
                    chosen_templates,
                    chosen_skills,
                    chosen_tools,
                    chosen_adapters,
                    check_present,
                    snapshot,
                )?;
            } else {
                visit(
                    &recurse.module_id,
                    depth + 1,
                    &[],
                    Some(remaining - 1),
                    _catalog,
                    module_map,
                    limits,
                    nodes,
                    order,
                    prompt,
                    done,
                    chosen_modules,
                    chosen_templates,
                    chosen_skills,
                    chosen_tools,
                    chosen_adapters,
                    check_present,
                    snapshot,
                )?;
            }
        }
        Ok(())
    }

    let mut done: std::collections::HashSet<String> = std::collections::HashSet::new();

    // Selection order governs composition (owner direction 2026-11-21,
    // retired the pre-foundation-first rule): L0 preamble → L1 identity →
    // L2 persona/veil → L3 doctrine → governance last, exactly as the
    // selection declares. Foundation is an INCLUSION GUARANTEE, not
    // precedence: a foundation module absent from the selection is appended
    // after the selection modules (sorted by id) so the base floor is never
    // dropped — but a selected foundation module renders in its selection
    // position, not first.

    // Selection modules in selection order.
    for id in selection.modules.clone() {
        visit(
            &id,
            1,
            &[],
            None,
            &catalog,
            &module_map,
            limits,
            &mut nodes,
            &mut order,
            &mut prompt,
            &mut done,
            &mut chosen_modules,
            &mut chosen_templates,
            &mut chosen_skills,
            &mut chosen_tools,
            &mut chosen_adapters,
            &check_present,
            &mut snapshot,
        )?;
    }
    // Foundation inclusion guarantee: selected foundation modules have
    // already rendered above; append the absent ones, sorted by id.
    let mut absent_foundations: Vec<&RuntimeModule> = catalog
        .modules
        .iter()
        .filter(|m| m.foundation && !done.contains(&m.id))
        .collect();
    absent_foundations.sort_by(|a, b| a.id.cmp(&b.id));
    for module in &absent_foundations {
        visit(
            &module.id,
            1,
            &[],
            None,
            &catalog,
            &module_map,
            limits,
            &mut nodes,
            &mut order,
            &mut prompt,
            &mut done,
            &mut chosen_modules,
            &mut chosen_templates,
            &mut chosen_skills,
            &mut chosen_tools,
            &mut chosen_adapters,
            &check_present,
            &mut snapshot,
        )?;
    }
    // Conflicts.
    let mut sorted_chosen = chosen_modules.clone();
    sorted_chosen.sort();
    for id in &sorted_chosen {
        if let Some(module) = module_map.get(id.as_str()) {
            for conflict in &module.conflicts {
                if list_has(&chosen_modules, conflict) {
                    return Err(format!("Module conflict: {id} / {conflict}"));
                }
            }
        }
    }

    // Module interface composition over the resolved closure.
    let ordered_modules: Vec<&RuntimeModule> = order
        .iter()
        .filter_map(|id| module_map.get(id.as_str()))
        .copied()
        .collect();
    validate_runtime_module_composition(&ordered_modules, &mut |binding| {
        snapshot(binding).map(|_| ())
    })?;

    // Pick each kind, sorted.
    let pick_sorted = |list: &mut Vec<String>| -> Vec<String> {
        let mut out = list.clone();
        out.sort();
        *list = out.clone();
        out
    };
    let sorted_tools_ids = pick_sorted(&mut chosen_tools.clone());
    let sorted_templates_ids = pick_sorted(&mut chosen_templates.clone());
    let sorted_skills_ids = pick_sorted(&mut chosen_skills.clone());
    let _sorted_adapters_ids = pick_sorted(&mut chosen_adapters.clone());

    // Templates: adapter references pull the adapter into chosen.
    for id in &sorted_templates_ids {
        if let Some(entry) = template_map.get(id.as_str())
            && let Some(adapter) = &entry.adapter_id
        {
            check_present("adapters", adapter)?;
            list_add(&mut chosen_adapters, adapter);
        }
    }
    // Re-sort adapters after the template pull.
    let mut final_adapters = chosen_adapters.clone();
    final_adapters.sort();

    let tools: Vec<Value> = sorted_tools_ids
        .iter()
        .filter_map(|id| tool_map.get(id.as_str()))
        .map(|t| serde_json::to_value(t).expect("tool serializes"))
        .collect();

    let reference = |entry_source: &SourceFile| -> Value {
        json!({ "locator": entry_source.path, "sha256": entry_source.sha256 })
    };

    let templates: Vec<Value> = sorted_templates_ids
        .iter()
        .filter_map(|id| template_map.get(id.as_str()))
        .map(|entry| {
            let _ = snapshot(&entry.source)?;
            let mut value = serde_json::to_value(entry).expect("template serializes");
            value["reference"] = reference(&entry.source);
            Ok(value)
        })
        .collect::<Result<Vec<_>, String>>()?;

    let skills: Vec<Value> = sorted_skills_ids
        .iter()
        .filter_map(|id| skill_map.get(id.as_str()))
        .map(|entry| {
            for tool in entry.requires_tools.clone().unwrap_or_default() {
                if !list_has(&chosen_tools, &tool) {
                    return Err(format!("Skill {} requires disabled tool: {tool}", entry.id));
                }
            }
            for adapter in entry.requires_adapters.clone().unwrap_or_default() {
                // Reference wart preserved: the error names entry.id
                // twice instead of the missing adapter.
                if !list_has(&chosen_adapters, &adapter) {
                    return Err(format!(
                        "Skill {} requires disabled adapter: {}",
                        entry.id, entry.id
                    ));
                }
            }
            let mut value = serde_json::to_value(entry).expect("skill serializes");
            value["reference"] = reference(&entry.source);
            Ok(value)
        })
        .collect::<Result<Vec<_>, String>>()?;

    let adapters: Vec<Value> = final_adapters
        .iter()
        .filter_map(|id| adapter_map.get(id.as_str()))
        .map(|entry| {
            for tool in &entry.requires_tools {
                if !list_has(&chosen_tools, tool) {
                    return Err(format!("Adapter requires disabled tool: {tool}"));
                }
            }
            let mut files_json = Vec::new();
            let mut all = vec![entry.source.clone()];
            all.extend(entry.support.iter().cloned());
            for binding in &all {
                files_json.push(snapshot(binding)?.to_json());
            }
            let mut value = serde_json::to_value(entry).expect("adapter serializes");
            value["files"] = Value::Array(files_json);
            Ok(value)
        })
        .collect::<Result<Vec<_>, String>>()?;

    // The skills index: compact, category-grouped.
    if !skills.is_empty() {
        let mut by_category: std::collections::BTreeMap<String, Vec<String>> =
            std::collections::BTreeMap::new();
        for skill in &skills {
            let category = skill["category"].as_str().unwrap_or("").to_owned();
            let id = skill["id"].as_str().unwrap_or("").to_owned();
            by_category.entry(category).or_default().push(id);
        }
        let mut index: Vec<String> = Vec::new();
        for (category, mut ids) in by_category {
            ids.sort();
            index.push(format!("- {category}: {}", ids.join(", ")));
        }
        prompt.push(format!(
            "{}\n{}\n{}",
            "## Selected runtime skills",
            "Use /skill:<id> to load a selected skill from its immutable session snapshot. Skill discovery does not authorize its effects.",
            index.join("\n")
        ));
    }

    // The modules in order, full descriptors.
    let modules_json: Vec<Value> = order
        .iter()
        .filter_map(|id| module_map.get(id.as_str()))
        .map(|m| serde_json::to_value(m).expect("module serializes"))
        .collect();

    let mut body = Map::new();
    body.insert("schema_version".to_owned(), json!(BUNDLE_SCHEMA));
    body.insert("selection".to_owned(), selection_value.clone());
    body.insert("moduleOrder".to_owned(), json!(order));
    body.insert("modules".to_owned(), Value::Array(modules_json));
    if !schema_ids.is_empty() {
        let schemas: Vec<Value> = schema_ids
            .iter()
            .map(|id| {
                let direction = match id.as_str() {
                    "core32-input" => "input",
                    "core32-output" => "output",
                    _ => "neutral",
                };
                let category = if id.starts_with("core32") {
                    "core32"
                } else if id == "proof-workflow" {
                    "proof"
                } else if id == "frontier-engineering-32" {
                    "frontier"
                } else if id == "ledger-edge" {
                    "provenance"
                } else if id == "governance-record" {
                    "governance"
                } else {
                    "provenance"
                };
                json!({ "id": id, "version": "v1", "direction": direction, "category": category })
            })
            .collect();
        body.insert("schemas".to_owned(), Value::Array(schemas));
    }
    body.insert("systemPrompt".to_owned(), json!(prompt.join("\n\n")));
    body.insert("tools".to_owned(), Value::Array(tools));
    body.insert("templates".to_owned(), Value::Array(templates));
    body.insert("skills".to_owned(), Value::Array(skills));
    body.insert("adapters".to_owned(), Value::Array(adapters));
    let mut files_sorted: Vec<SnapshotFile> = files.values().cloned().collect();
    files_sorted.sort_by(|a, b| a.path.cmp(&b.path));
    body.insert(
        "files".to_owned(),
        Value::Array(files_sorted.iter().map(SnapshotFile::to_json).collect()),
    );

    let body_value = Value::Object(body);
    if body_value["systemPrompt"].as_str().map_or(0, str::len) as i64 > limits.max_bytes {
        return Err("Rendered prompt budget exceeded".to_owned());
    }
    let canonical = canonical_json(&body_value)?;
    if canonical.len() as i64 > limits.max_bytes * 2 + 65536 {
        return Err("Compiled snapshot budget exceeded".to_owned());
    }
    let digest = sha256_str(&canonical);
    let mut bundle = body_value;
    bundle["digest"] = json!(digest);
    Ok(CompiledRuntimeBundle { value: bundle })
}
