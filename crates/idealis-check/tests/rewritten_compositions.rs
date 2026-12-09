//! Every `X.project.json` in the examples has an `X.project.ideal` written
//! with `import`, `export model`, `instance` and `connect` (plan 0164 S5).
//! Both forms give the same answers, linked model, public API, contracts,
//! dictionary and capabilities when run from the repository root, as the
//! examples document.
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Command;

const COMMANDS: &[&[&str]] = &[
    // Every checker is compared once by evals/experiments/ideal-rewrite/verdicts.py.
    &["MODEL"],
    &["generate", "MODEL", "ir"],
    &["generate", "MODEL", "typescript", "--public"],
    &["contracts", "MODEL"],
    &["generate", "MODEL", "dictionary"],
    &["generate", "MODEL", "glossary-localized"],
    &["capabilities", "MODEL"],
];

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap()
}

fn manifests(directory: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(directory).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            manifests(&path, out);
        } else if path.to_string_lossy().ends_with(".project.json") {
            out.push(path);
        }
    }
}

/// Contract results point at the component's own file, which differs by form.
fn without_sources(value: &mut Value) {
    match value {
        Value::Object(map) => {
            map.remove("source");
            map.values_mut().for_each(without_sources);
        }
        Value::Array(items) => items.iter_mut().for_each(without_sources),
        _ => {}
    }
}

fn run(args: &[&str], model: &str) -> (Option<i32>, String) {
    let args: Vec<_> = args
        .iter()
        .map(|arg| if *arg == "MODEL" { model } else { arg })
        .collect();
    let output = Command::new(env!("CARGO_BIN_EXE_idealis-check"))
        .current_dir(root())
        .args(&args)
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    let text = match serde_json::from_str::<Value>(&stdout) {
        Ok(mut value) => {
            without_sources(&mut value);
            serde_json::to_string_pretty(&value).unwrap()
        }
        Err(_) => format!("{stdout}{}", String::from_utf8_lossy(&output.stderr)),
    };
    let name = Path::new(model).file_name().unwrap().to_string_lossy();
    (
        output.status.code(),
        text.replace(name.as_ref(), "MANIFEST"),
    )
}

#[test]
fn each_manifest_and_its_ideal_composition_agree() {
    let root = root();
    let mut found = Vec::new();
    manifests(&root.join("examples"), &mut found);
    found.sort();
    assert_eq!(found.len(), 12, "{found:?}");
    let pairs: Vec<_> = found
        .iter()
        .map(|json| {
            let json = json
                .strip_prefix(&root)
                .unwrap()
                .to_string_lossy()
                .into_owned();
            let ideal = json.replace(".project.json", ".project.ideal");
            assert!(root.join(&ideal).is_file(), "{ideal} is missing");
            (json, ideal)
        })
        .collect();
    let failures: Vec<String> = std::thread::scope(|scope| {
        let handles: Vec<_> = pairs
            .iter()
            .map(|(json, ideal)| {
                scope.spawn(move || {
                    COMMANDS
                        .iter()
                        .filter_map(|args| {
                            let before = run(args, json);
                            let after = run(args, ideal);
                            (before != after).then(|| {
                                format!(
                                    "{ideal} {args:?}: {:?} vs {:?}\n{}",
                                    before.0,
                                    after.0,
                                    after.1.lines().take(3).collect::<Vec<_>>().join("\n")
                                )
                            })
                        })
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        handles
            .into_iter()
            .flat_map(|handle| handle.join().unwrap())
            .collect()
    });
    assert!(failures.is_empty(), "{}", failures.join("\n\n"));
}

#[test]
fn contracts_point_at_the_component_file() {
    let model = "examples/model-patterns/offline-merge/two-stores/model.project.ideal";
    let output = Command::new(env!("CARGO_BIN_EXE_idealis-check"))
        .current_dir(root())
        .args(["contracts", model])
        .output()
        .unwrap();
    let report = String::from_utf8_lossy(&output.stdout);
    assert!(
        report.contains("two-stores/storage.component.ideal:"),
        "{report}"
    );
}
