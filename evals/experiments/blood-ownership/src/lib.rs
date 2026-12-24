//! Plans 0182 and 0183: Blood's ownership rules as an `.ideal` model, and the programs
//! drawn from it judged by Blood's own checker.
//!
//! The transitions live in `ownership.ideal` alone. This crate walks them with
//! the reference evaluator, writes statement sequences as Blood source, and
//! compares accept or refuse. Plan 0184 asks `idealis-check` for the
//! counterexamples of the broken checkers.
pub mod blood;
pub mod measure;
pub mod oracle;
pub mod program;
pub mod refute;

use std::path::{Path, PathBuf};

pub fn crate_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

pub fn root() -> PathBuf {
    let up = crate_dir().join("../../..");
    up.canonicalize().unwrap_or(up)
}

pub fn read(path: &Path) -> Result<String, String> {
    std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))
}
