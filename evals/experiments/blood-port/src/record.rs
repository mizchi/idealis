//! What a run was made of.
use crate::Failure;
use serde_json::{Map, Value, json};
use std::path::{Path, PathBuf};
use std::process::Command;

fn output(root: &Path, program: &str, arguments: &[&str]) -> Result<String, Failure> {
    let output = Command::new(program)
        .current_dir(root)
        .args(arguments)
        .output()?;
    if !output.status.success() {
        return Err(format!("{program} {arguments:?} ended with {}", output.status).into());
    }
    Ok(String::from_utf8(output.stdout)?)
}

fn digest(root: &Path, path: &str) -> Result<Value, Failure> {
    let line = output(root, "sha256sum", &[path])?;
    Ok(line.split(' ').next().unwrap_or_default().into())
}

pub fn manifest(root: &Path, seed: u64, oracles: &[(&str, PathBuf)]) -> Result<Value, Failure> {
    let mut sources = Map::new();
    let files = output(
        root,
        "git",
        &[
            "ls-files",
            "blood",
            "evals/experiments/blood-port",
            "fixtures/blood-port",
        ],
    )?;
    for path in files.lines().filter(|path| !path.ends_with(".md")) {
        sources.insert(path.to_owned(), digest(root, path)?);
    }
    let mut programs = Map::new();
    for name in ["smt", "tla", "tlc"] {
        programs.insert(name.to_owned(), digest(root, &format!("blood/bin/{name}"))?);
    }
    let mut digests = Map::new();
    for (name, path) in oracles {
        digests.insert((*name).to_owned(), digest(root, &path.to_string_lossy())?);
    }
    let dirty = output(root, "git", &["status", "--porcelain"])?;
    Ok(json!({
        "plan": "evals/plans/0185-blood-port.md",
        "revision": output(root, "git", &["rev-parse", "HEAD"])?.trim(),
        "dirtyPaths": dirty.lines().collect::<Vec<_>>(),
        "seed": format!("{seed:#x}"),
        "blood": output(root, "blood", &["--version"])?.trim(),
        "programs": programs,
        "oracles": digests,
        "sources": sources,
    }))
}
