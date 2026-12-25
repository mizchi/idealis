//! The core of the language and the SAT extension (#323,
//! docs/language-core.md): every refusal of a checker on the examples and
//! fixtures is one the document lists for that checker, and every listed
//! refusal still occurs.
use idealis_check::Support;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// (checker, class in docs/language-core.md, text the reason contains).
const REFUSALS: &[(&str, &str, &str)] = &[
    // A language rule every checker applies (#321).
    (
        "explicit",
        "domain-outside-scope",
        "may hold integers outside the scope Int",
    ),
    (
        "reference",
        "domain-outside-scope",
        "may hold integers outside the scope Int",
    ),
    (
        "rprob",
        "domain-outside-scope",
        "may hold integers outside the scope Int",
    ),
    (
        "sat",
        "domain-outside-scope",
        "may hold integers outside the scope Int",
    ),
    ("explicit", "size", "value materialization limit"),
    ("reference", "temporal", "only checks state properties"),
    (
        "rprob",
        "choose-may-be-empty",
        "choose from a set not shown nonempty",
    ),
    ("rprob", "size", "atoms in the universe"),
    ("rprob", "size", "finite candidate domain exceeds 20 tuples"),
    ("sat", "sequences", "sequences and payload variants"),
    ("sat", "records", "records: no Alloy lowering"),
    ("sat", "temporal", "compiles only until and unless temporal"),
    ("sat", "deadlock", "does not compile deadlock"),
    (
        "sat",
        "always-reachable",
        "does not compile always reachable properties",
    ),
    (
        "rprob",
        "always-reachable",
        "does not answer always reachable properties",
    ),
    ("sat", "division", "integer division has no Alloy lowering"),
    ("sat", "extremum", "max and min have no Alloy lowering"),
    ("sat", "range-sorts", "range sorts have no Alloy lowering"),
    (
        "sat",
        "fold",
        "fold(x: S, acc = init | e) has no Alloy lowering",
    ),
    (
        "sat",
        "choose-may-be-empty",
        "choose from a set not shown nonempty",
    ),
    ("sat", "choose-may-be-empty", "has no Alloy lowering"),
    ("sat", "size", "atoms exceed Alloy's universe"),
    ("sat", "size", "maximum of 15 atoms or tuples"),
    ("sat", "size", "-bit Alloy integers"),
    ("sat", "size", "may leave Alloy's widest integers"),
];

fn ideal_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            ideal_files(&path, out);
        } else if path.extension().is_some_and(|ext| ext == "ideal")
            && !path.to_string_lossy().ends_with(".spec.ideal")
        {
            out.push(path);
        }
    }
}

#[test]
fn each_checker_refuses_only_what_the_document_lists() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut files = Vec::new();
    ideal_files(&root.join("examples"), &mut files);
    ideal_files(&root.join("fixtures"), &mut files);
    files.sort();
    let checkers = idealis_check::checkers();
    let mut models = 0;
    let mut used = BTreeSet::new();
    let mut unlisted: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for path in &files {
        // Fragments, components and fixtures that expect an error do not
        // load on their own; they have no questions to answer.
        let Ok((model, _)) =
            idealis_check::project::load_configurable_model_source(path.to_str().unwrap())
        else {
            continue;
        };
        // As the CLI does, a model with configs is asked one config at a
        // time.
        let names: Vec<String> = model.config_names().map(str::to_owned).collect();
        let configured: Vec<_> = if names.is_empty() {
            vec![model.into_model()]
        } else {
            names
                .iter()
                .map(|name| model.configured(name).unwrap().into_model())
                .collect()
        };
        for model in configured {
            models += 1;
            for question in idealis_check::questions(&model) {
                if model.skipped(&question.name).is_some() {
                    continue;
                }
                let asked = model.asking(&question.name);
                for checker in &checkers {
                    let Support::No(reason) = checker.supports(&asked, &question) else {
                        continue;
                    };
                    match REFUSALS.iter().position(|(name, _, text)| {
                        *name == checker.name() && reason.contains(text)
                    }) {
                        Some(row) => {
                            used.insert(row);
                        }
                        None => unlisted
                            .entry(format!("{}: {reason}", checker.name()))
                            .or_default()
                            .push(path.strip_prefix(&root).unwrap().display().to_string()),
                    }
                }
            }
        }
    }
    assert!(models >= 250, "only {models} models loaded");
    assert!(
        unlisted.is_empty(),
        "refusals docs/language-core.md does not list:\n{unlisted:#?}"
    );
    let stale: Vec<_> = REFUSALS
        .iter()
        .enumerate()
        .filter(|(row, _)| !used.contains(row))
        .map(|(_, refusal)| refusal)
        .collect();
    assert!(
        stale.is_empty(),
        "listed refusals no model gets; update docs/language-core.md: {stale:?}"
    );
}

#[test]
fn the_document_names_every_class() {
    let document = include_str!("../../../docs/language-core.md");
    for (checker, class, _) in REFUSALS {
        assert!(
            document.contains(&format!("`{checker}`")) && document.contains(&format!("`{class}`")),
            "docs/language-core.md lacks {checker} or {class}"
        );
    }
}

/// A model whose configs give its scope has no scope of its own: before a
/// config is chosen, every checker refuses it instead of panicking.
#[test]
fn a_model_before_its_config_is_chosen_is_refused_not_a_panic() {
    let source = "model Readers {
  entity Handler
  var read: set Handler
  init { no read }
  behavior see(h: Handler) { guard { h not in read } update { read = read + h } }
  invariant Few { #read <= 3 }
  config two { scope Handler = 2 }
}";
    let model = idealis_model::parse(source).unwrap();
    for question in idealis_check::questions(&model) {
        for checker in idealis_check::checkers() {
            let support = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                checker.supports(&model.asking(&question.name), &question)
            }));
            let Ok(support) = support else {
                panic!("{} panicked on {}", checker.name(), question.name);
            };
            assert!(
                matches!(&support, Support::No(reason) if reason.contains("Handler")),
                "{}: {support:?}",
                checker.name()
            );
        }
    }
}
