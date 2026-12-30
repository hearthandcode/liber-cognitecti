//! Neutral kernel compiler and bundle validator.
//!
//! The library exposes only the compile-and-validate closure required by the
//! supplied kernel root. It carries no default filesystem root and no house
//! path pins. The binary requires an explicit root or `PROJECTION_KERNEL_ROOT`.

#![forbid(unsafe_code)]

pub mod bundle_validate;
pub mod canonical;
pub mod compiler;
pub mod contracts;
pub mod module_interfaces;
pub mod validate;

pub use bundle_validate::validate_runtime_bundle;
pub use compiler::compile_with_reader;
