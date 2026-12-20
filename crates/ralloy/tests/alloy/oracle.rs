//! Shared by the Alloy recorder example and the replay test: the corpus, the
//! observation compared against Alloy 6.2.0 and how ralloy produces it.
#![allow(dead_code)]
use ralloy::{Model, Status};
use roracle::Observation;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Work budget per command; reaching it is `unknown`, never agreement.
pub const BUDGET: u64 = 50_000_000;

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct AlloyModel {
    pub source: String,
    /// Modules the model `open`s, by path: Alloy's `util` for a model that
    /// opens it, and the upstream models' own.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub modules: BTreeMap<String, String>,
}

/// Whether each labeled command has a solution: an instance for `run`, a
/// counterexample for `check`.
pub type Outcomes = BTreeMap<String, bool>;

pub fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/alloy")
}

/// The `.als` models of one corpus group, sorted by file name.
pub fn models(group: &str) -> Vec<(String, AlloyModel)> {
    let mut paths: Vec<_> = std::fs::read_dir(root().join(group))
        .unwrap_or_else(|error| panic!("{group}: {error}"))
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|extension| extension == "als"))
        .collect();
    paths.sort();
    paths
        .into_iter()
        .map(|path| {
            let id = path.file_stem().unwrap().to_string_lossy().into_owned();
            let source = std::fs::read_to_string(&path).unwrap();
            let modules = if source.contains("open util/") {
                util_modules()
            } else {
                BTreeMap::new()
            };
            (id, AlloyModel { source, modules })
        })
        .collect()
}

/// The models shipped with Alloy 6.2.0 (`upstream/models`), by their path
/// below it without `.als`. Each one carries the modules it can `open`:
/// Alloy's `util` and every `.als` below the model's root, which is the
/// file's directory with the `module` path taken off its end (Alloy's own
/// rule; the file's directory when the path does not end in it).
pub fn upstream_models() -> Vec<(String, AlloyModel)> {
    let models = root().join("upstream/models");
    let util = util_modules();
    als_files(&models)
        .into_iter()
        .map(|path| {
            let source = std::fs::read_to_string(&path).unwrap();
            let id = key(&models, &path);
            let module = source
                .split_whitespace()
                .collect::<Vec<_>>()
                .windows(2)
                .find(|pair| pair[0] == "module")
                .map(|pair| pair[1].split('[').next().unwrap().to_owned());
            let stem = path.with_extension("");
            let model_root = module
                .as_deref()
                .and_then(|module| {
                    let stem = stem.to_string_lossy();
                    stem.strip_suffix(module)
                        .filter(|rest| rest.ends_with('/'))
                        .map(PathBuf::from)
                })
                .unwrap_or_else(|| path.parent().unwrap().to_path_buf());
            let mut modules = util.clone();
            for other in als_files(&model_root) {
                if other != path {
                    modules.insert(
                        key(&model_root, &other),
                        std::fs::read_to_string(&other).unwrap(),
                    );
                }
            }
            (id, AlloyModel { source, modules })
        })
        .collect()
}

/// Alloy 6.2.0's `util` modules (`upstream/util`), by `util/name`.
fn util_modules() -> BTreeMap<String, String> {
    als_files(&root().join("upstream/util"))
        .into_iter()
        .map(|path| {
            let name = path.file_stem().unwrap().to_string_lossy().into_owned();
            (
                format!("util/{name}"),
                std::fs::read_to_string(&path).unwrap(),
            )
        })
        .collect()
}

/// Every `.als` below `directory`, sorted.
fn als_files(directory: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![directory.to_path_buf()];
    while let Some(directory) = stack.pop() {
        for entry in std::fs::read_dir(&directory).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().is_some_and(|extension| extension == "als") {
                out.push(path);
            }
        }
    }
    out.sort();
    out
}

/// `path` below `base`, `/`-separated and without `.als`.
fn key(base: &Path, path: &Path) -> String {
    let relative = path.strip_prefix(base).unwrap().with_extension("");
    relative
        .components()
        .map(|component| component.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}

/// Analyzes every command. A found instance must also pass ralloy's own
/// instance check, so an answer the evaluator cannot reproduce is invalid.
pub fn ralloy(model: &AlloyModel) -> Observation<Outcomes> {
    ralloy_except(model, &[])
}

/// Like `ralloy`, leaving out the commands labeled in `skipped`.
pub fn ralloy_except(model: &AlloyModel, skipped: &[&str]) -> Observation<Outcomes> {
    analyze_all(model, skipped, false, BUDGET)
}

/// Like `ralloy`, keying each command by its index (`00`, `01`, ...) as the
/// upstream recording does: Alloy's receipts merge commands of one name.
pub fn ralloy_by_index(model: &AlloyModel) -> Observation<Outcomes> {
    analyze_all(model, &[], true, UPSTREAM_BUDGET)
}

/// Work budget per command of the upstream group: lower than `BUDGET` so the
/// replay stays short; reaching it is `unknown`, never agreement.
pub const UPSTREAM_BUDGET: u64 = 5_000_000;

fn analyze_all(
    model: &AlloyModel,
    skipped: &[&str],
    by_index: bool,
    budget: u64,
) -> Observation<Outcomes> {
    let parsed = match Model::parse_with_modules(&model.source, &model.modules) {
        Ok(parsed) => parsed,
        Err(error) => {
            return Observation::Error {
                message: error.to_string(),
            };
        }
    };
    let mut outcomes = Outcomes::new();
    for (index, command) in parsed.commands().iter().enumerate() {
        if skipped.contains(&command.label.as_str()) {
            continue;
        }
        let analysis = match parsed.analyze(index, budget) {
            Ok(analysis) => analysis,
            Err(error) => {
                return Observation::Error {
                    message: format!("{}: {error}", command.label),
                };
            }
        };
        let solved = match analysis.status {
            Status::Instance | Status::Counterexample => true,
            Status::NoInstance | Status::NoCounterexample => false,
            Status::Unknown => {
                return Observation::Unknown {
                    reason: format!("{}: work budget", command.label),
                };
            }
        };
        if let Some(instance) = &analysis.instance {
            // A run instance satisfies its body; a check counterexample
            // satisfies the facts and violates the assertion.
            let expected = match command.kind {
                ralloy::Kind::Run => (ralloy::CheckStatus::Matched, None),
                ralloy::Kind::Check => (
                    ralloy::CheckStatus::Mismatch,
                    Some(ralloy::CheckReason::Property),
                ),
            };
            let checked = parsed.check_instance(index, instance, budget);
            if !matches!(checked, Ok(ref check) if (check.status, check.reason) == expected) {
                return Observation::Invalid {
                    reason: format!("{}: instance fails its own check", command.label),
                };
            }
        }
        let key = if by_index {
            format!("{index:02}")
        } else {
            command.label.clone()
        };
        outcomes.insert(key, solved);
    }
    Observation::value(outcomes)
}
