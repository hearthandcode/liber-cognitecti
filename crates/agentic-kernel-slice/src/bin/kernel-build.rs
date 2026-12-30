//! Compile and validate one explicit kernel root, and initialize a starter root.
//!
//! Usage:
//!   kernel-build init <kernel-root>
//!   kernel-build <kernel-root> [--out <bundle.json>] [--check]
//!
//! No house path is used. If the positional root is omitted, the caller must
//! provide `PROJECTION_KERNEL_ROOT`. `--check` validates without writing.

use std::path::{Path, PathBuf};

use agentic_kernel_slice::contracts::SourceFile;
use agentic_kernel_slice::{
    bundle_validate::validate_runtime_bundle, canonical::sha256_hex, compile_with_reader,
};

/// The starter module this binary writes when it initializes a root. The
/// digest of the written file is computed at runtime from the bytes on disk;
/// no digest is embedded in the program.
const STARTER_MODULE_ID: &str = "user.core";
const STARTER_MODULE_VERSION: &str = "1.0.0";
const STARTER_MODULE_PATH: &str = "modules/core.md";
const STARTER_MODULE_CONTENT: &str = r#"# Starter kernel

This starter module is yours. Replace it with your own kernel text, then run
`kernel-build init <dir>` again so the catalog digest matches the file you wrote.
"#;
const STARTER_MAX_DEPTH: usize = 4;
const STARTER_MAX_NODES: usize = 16;
const STARTER_MAX_BYTES: usize = 1048576;

fn main() {
    if let Err(error) = run() {
        eprintln!("kernel-build: {error}");
        std::process::exit(1);
    }
}

fn run() -> Result<(), String> {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    if arguments.first().map(String::as_str) == Some("init") {
        return initialize(&arguments[1..]);
    }

    let mut root: Option<PathBuf> = None;
    let mut output: Option<PathBuf> = None;
    let mut check_only = false;
    let mut iterator = arguments.into_iter();
    while let Some(argument) = iterator.next() {
        match argument.as_str() {
            "--check" => check_only = true,
            "--out" => {
                let value = iterator.next().ok_or("--out needs a path")?;
                output = Some(PathBuf::from(value));
            }
            "--help" | "-h" => {
                println!("kernel-build init <kernel-root>");
                println!("kernel-build <kernel-root> [--out <bundle.json>] [--check]");
                return Ok(());
            }
            value if value.starts_with('-') => return Err(format!("unknown option {value}")),
            value => {
                if root.is_some() {
                    return Err("only one kernel root may be supplied".to_owned());
                }
                root = Some(PathBuf::from(value));
            }
        }
    }

    let root = match root {
        Some(path) => path,
        None => PathBuf::from(
            std::env::var("PROJECTION_KERNEL_ROOT")
                .map_err(|_| "supply a kernel root or PROJECTION_KERNEL_ROOT".to_owned())?,
        ),
    }
    .canonicalize()
    .map_err(|error| format!("kernel root: {error}"))?;

    let catalog = read_json(&root.join("catalog.json"))?;
    let selection = read_json(&root.join("selection.json"))?;
    let source_root = root.clone();
    let reader = move |binding: &SourceFile| -> Result<Vec<u8>, String> {
        let path = source_root.join(&binding.path);
        let relative = path
            .strip_prefix(&source_root)
            .map_err(|_| "source escapes the kernel root".to_owned())?;
        if relative
            .components()
            .any(|component| component == std::path::Component::ParentDir)
        {
            return Err("source escapes the kernel root".to_owned());
        }
        let canonical = path
            .canonicalize()
            .map_err(|error| format!("read {}: {error}", path.display()))?;
        if !canonical.starts_with(&source_root) {
            return Err("source escapes the kernel root".to_owned());
        }
        std::fs::read(&canonical).map_err(|error| format!("read {}: {error}", canonical.display()))
    };

    let bundle = compile_with_reader(&catalog, &selection, &reader)?;
    validate_runtime_bundle(&bundle.value)?;
    let digest = bundle
        .value
        .get("digest")
        .and_then(|value| value.as_str())
        .ok_or("compiled bundle has no digest")?;

    if check_only {
        println!("valid kernel bundle {digest}");
        return Ok(());
    }

    let output = output.unwrap_or_else(|| root.join("build/bundle.json"));
    if let Some(parent) = output.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|error| format!("create output directory: {error}"))?;
    }
    let mut text = serde_json::to_string_pretty(&bundle.value)
        .map_err(|error| format!("serialize bundle: {error}"))?;
    text.push('\n');
    std::fs::write(&output, text).map_err(|error| format!("write bundle: {error}"))?;
    println!("wrote {digest} to {}", output.display());
    Ok(())
}

/// Write a starter root: the module file (when it is absent) and the catalog
/// and selection that name it. The catalog's source digest is computed from
/// the bytes on disk, so an edited module is re-digested by running init
/// again. An existing module is preserved; the generated catalog and selection
/// are rewritten to describe the current module.
fn initialize(arguments: &[String]) -> Result<(), String> {
    let mut directory: Option<PathBuf> = None;
    for argument in arguments {
        if argument.starts_with('-') {
            return Err(format!("unknown option {argument}"));
        }
        if directory.is_some() {
            return Err("only one starter root may be supplied".to_owned());
        }
        directory = Some(PathBuf::from(argument));
    }
    let directory = directory.ok_or("init needs a directory to write")?;
    write_starter_root(&directory)
}

fn write_starter_root(directory: &Path) -> Result<(), String> {
    let module_path = directory.join(STARTER_MODULE_PATH);
    if !module_path.exists() {
        if let Some(parent) = module_path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|error| format!("create {}: {error}", parent.display()))?;
        }
        std::fs::write(&module_path, STARTER_MODULE_CONTENT)
            .map_err(|error| format!("write {}: {error}", module_path.display()))?;
    }
    let bytes = std::fs::read(&module_path)
        .map_err(|error| format!("read {}: {error}", module_path.display()))?;
    let digest = sha256_hex(&bytes);
    let catalog = serde_json::json!({
        "schema_version": "hcc.runtime-catalog.v1",
        "modules": [
            {
                "id": STARTER_MODULE_ID,
                "version": STARTER_MODULE_VERSION,
                "source": { "path": STARTER_MODULE_PATH, "sha256": digest.clone() },
                "foundation": true,
                "requires": [],
                "conflicts": [],
                "children": [],
                "tools": [],
                "skills": [],
                "templates": [],
                "adapters": []
            }
        ],
        "templates": [],
        "skills": [],
        "tools": [],
        "adapters": []
    });
    let selection = serde_json::json!({
        "schema_version": "hcc.runtime-selection.v1",
        "modules": [STARTER_MODULE_ID],
        "templates": [],
        "skills": [],
        "tools": [],
        "adapters": [],
        "limits": {
            "maxDepth": STARTER_MAX_DEPTH,
            "maxNodes": STARTER_MAX_NODES,
            "maxBytes": STARTER_MAX_BYTES
        }
    });
    write_json(&directory.join("catalog.json"), &catalog)?;
    write_json(&directory.join("selection.json"), &selection)?;
    println!("initialized {}", directory.display());
    println!("module {STARTER_MODULE_ID} {STARTER_MODULE_VERSION} digest {digest}");
    Ok(())
}

fn write_json(path: &Path, value: &serde_json::Value) -> Result<(), String> {
    let mut text = serde_json::to_string_pretty(value)
        .map_err(|error| format!("serialize {}: {error}", path.display()))?;
    text.push('\n');
    std::fs::write(path, text).map_err(|error| format!("write {}: {error}", path.display()))
}

fn read_json(path: &Path) -> Result<serde_json::Value, String> {
    let bytes = std::fs::read(path).map_err(|error| format!("read {}: {error}", path.display()))?;
    serde_json::from_slice(&bytes).map_err(|error| format!("parse {}: {error}", path.display()))
}
