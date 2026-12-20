//! The binders the parser reports for every model of the corpus (#227):
//! renaming each binder at its offset and its uses gives the same model,
//! and a composition renames every component binder that a root name
//! clashes with.
use idealis_check::project;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The model files of the corpus. A directory or entry that cannot be read
/// fails the test, so an unreadable tree cannot drop models from the check.
fn corpus() -> Vec<PathBuf> {
    fn walk(directory: &Path, files: &mut Vec<PathBuf>) {
        let entries = std::fs::read_dir(directory)
            .unwrap_or_else(|error| panic!("{}: {error}", directory.display()));
        for entry in entries {
            let entry = entry.unwrap_or_else(|error| panic!("{}: {error}", directory.display()));
            let path = entry.path();
            let kind = entry
                .file_type()
                .unwrap_or_else(|error| panic!("{}: {error}", path.display()));
            if kind.is_dir() {
                walk(&path, files);
            } else if path
                .extension()
                .is_some_and(|extension| extension == "ideal")
            {
                files.push(path);
            }
        }
    }
    let mut files = Vec::new();
    walk(&root().join("examples"), &mut files);
    walk(&root().join("fixtures"), &mut files);
    files.sort();
    files
}

/// The corpus files that are not one model on their own: component and
/// type files a composition imports, specifications, files with more than
/// one model, and models the parser must reject. Every other file must
/// parse, so that a parser regression cannot drop a model from the check.
const NOT_STANDALONE: &[&str] = &[
    "examples/model-patterns/browser/history.ideal",
    "examples/model-patterns/fifo/mailbox.ideal",
    "examples/model-patterns/library-membership/delivery.ideal",
    "examples/model-patterns/library-membership/dictionary.ideal",
    "examples/model-patterns/library-membership/eligibility-interface.ideal",
    "examples/model-patterns/library-membership/library.ideal",
    "examples/model-patterns/library-membership/membership.ideal",
    "examples/model-patterns/library-membership/system.ideal",
    "examples/model-patterns/library-membership/types.ideal",
    "examples/model-patterns/object-store/single-key.ideal",
    "examples/model-patterns/offline-merge/handoff/delivery.ideal",
    "examples/model-patterns/offline-merge/handoff/storage.ideal",
    "examples/model-patterns/offline-merge/two-stores/contract.ideal",
    "examples/model-patterns/offline-merge/two-stores/delivery-harness.ideal",
    "examples/model-patterns/offline-merge/two-stores/delivery.ideal",
    "examples/model-patterns/offline-merge/two-stores/receipt-interface.ideal",
    "examples/model-patterns/offline-merge/two-stores/request-types.ideal",
    "examples/model-patterns/offline-merge/two-stores/storage.ideal",
    "examples/model-patterns/worker-locks/ordered.ideal",
    "examples/model-patterns/worker-locks/reversed.ideal",
    "examples/model-patterns/worker-microblog/consumer.ideal",
    "examples/model-patterns/worker-microblog/delivery.ideal",
    "examples/model-patterns/worker-microblog/posts.ideal",
    "examples/model-patterns/worker-microblog/queue.ideal",
    "examples/model-patterns/worker-microblog/relay.ideal",
    "examples/model-patterns/worker-microblog/system.ideal",
    "examples/model-patterns/worker-microblog/timeline.ideal",
    "examples/model-patterns/worker-microblog/types.ideal",
    "examples/model-patterns/worker-microblog/users.ideal",
    "fixtures/constants/unpinned.ideal",
    "fixtures/law-examples/library/spec.ideal",
    "fixtures/models/two-lights.ideal",
    "fixtures/rcheck/linked/raft/domain.ideal",
    "fixtures/rcheck/linked/raft/election.ideal",
    "fixtures/rcheck/linked/withdrawal/domain.ideal",
    "fixtures/rcheck/linked/withdrawal/withdrawal.ideal",
    "fixtures/row-assignment/snapshot.ideal",
    "fixtures/row-assignment/trap.ideal",
];

/// The compositions that select one of several models or configs, which
/// the loader without `--model` or `--config` refuses.
const SELECTS_A_MODEL: &[&str] = &[
    "fixtures/composition/timed-wait/wait.ideal",
    "fixtures/composition/timed-wait/watch.ideal",
    "fixtures/configs/composition/system.ideal",
    "fixtures/constants/composition/system.ideal",
    "fixtures/models/composed.ideal",
    "fixtures/models/extends/cap.ideal",
    "fixtures/models/extends/trace.ideal",
    "fixtures/named-members/composed/system.ideal",
];

/// The corpus path of `path`, as the exclusion lists write it.
fn relative(path: &Path) -> String {
    path.strip_prefix(root())
        .unwrap()
        .to_string_lossy()
        .replace('\\', "/")
}

/// Fails unless the files that did not load are exactly `excluded`.
fn assert_excluded(skipped: &[String], excluded: &[&str]) {
    let skipped: BTreeSet<&str> = skipped.iter().map(String::as_str).collect();
    let excluded: BTreeSet<&str> = excluded.iter().copied().collect();
    assert!(
        skipped.is_subset(&excluded),
        "corpus files that no longer load: {:?}",
        skipped.difference(&excluded).collect::<Vec<_>>()
    );
    assert!(
        excluded.is_subset(&skipped),
        "excluded corpus files that load now; remove them from the list: {:?}",
        excluded.difference(&skipped).collect::<Vec<_>>()
    );
}

fn is_composition(text: &str) -> bool {
    text.lines().any(|line| {
        ["instance ", "import ", "export "]
            .iter()
            .any(|word| line.trim_start().starts_with(word))
    })
}

/// `text` with each `(character offset, length)` replaced by `name(offset)`.
fn replace(text: &str, spans: &[(usize, String)], fresh: impl Fn(&str) -> String) -> String {
    let bytes: Vec<usize> = text.char_indices().map(|(byte, _)| byte).collect();
    let mut spans: Vec<(usize, &String)> = spans
        .iter()
        .map(|(offset, name)| (bytes[*offset], name))
        .collect();
    spans.sort();
    spans.dedup();
    let mut out = text.to_owned();
    for (byte, name) in spans.into_iter().rev() {
        assert_eq!(&text[byte..byte + name.len()], name.as_str());
        out.replace_range(byte..byte + name.len(), &fresh(name));
    }
    out
}

/// A tag that none of `texts` contains, so names made with it are fresh.
fn fresh_tag(texts: &[&str]) -> String {
    (0..)
        .map(|n| format!("zq{n}"))
        .find(|tag| texts.iter().all(|text| !text.contains(tag.as_str())))
        .expect("a free tag")
}

/// The model of a flattened `text` with the `i`th binder the parser reports
/// and its uses named `{tag}b{i}`.
fn binders_by_position(text: &str, tag: &str) -> idealis_model::Model {
    let bytes: Vec<usize> = text.char_indices().map(|(byte, _)| byte).collect();
    let mut spans: Vec<(usize, usize, String)> = idealis_model::binders(text)
        .unwrap()
        .into_iter()
        .enumerate()
        .flat_map(|(index, binder)| {
            let length = binder.name.len();
            std::iter::once(binder.offset)
                .chain(binder.uses)
                .map(move |offset| (offset, length, format!("{tag}b{index}")))
        })
        .map(|(offset, length, name)| (bytes[offset], length, name))
        .collect();
    spans.sort();
    spans.dedup();
    let mut out = text.to_owned();
    for (byte, length, name) in spans.into_iter().rev() {
        out.replace_range(byte..byte + length, &name);
    }
    idealis_model::parse_located(&out)
        .unwrap_or_else(|error| panic!("{error:?}\n{out}"))
        .model
}

#[test]
fn renaming_every_binder_the_parser_reports_keeps_the_model() {
    let mut checked = 0;
    let mut renamed = 0;
    let mut skipped = Vec::new();
    for path in corpus() {
        let text = std::fs::read_to_string(&path).unwrap();
        if is_composition(&text) {
            continue;
        }
        let Ok(original) = idealis_model::parse_located(&text) else {
            skipped.push(relative(&path));
            continue;
        };
        let binders = idealis_model::binders(&text)
            .unwrap_or_else(|error| panic!("{}: {error:?}", path.display()));
        let spans: Vec<(usize, String)> = binders
            .iter()
            .flat_map(|binder| {
                std::iter::once(binder.offset)
                    .chain(binder.uses.iter().copied())
                    .map(|offset| (offset, binder.name.clone()))
            })
            .collect();
        let tag = fresh_tag(&[&text]);
        let changed = replace(&text, &spans, |name| format!("{name}_{tag}"));
        let model = idealis_model::parse_located(&changed).unwrap_or_else(|error| {
            panic!("{}: renamed binders: {error:?}\n{changed}", path.display())
        });
        assert_eq!(
            format!("{:?}", model.model).replace(&format!("_{tag}\""), "\""),
            format!("{:?}", original.model),
            "{}",
            path.display()
        );
        checked += 1;
        renamed += binders.len();
    }
    assert_excluded(&skipped, NOT_STANDALONE);
    assert!(checked > 150, "{checked} models");
    assert!(renamed > 400, "{renamed} binders");
}

/// Each composition of the corpus with a root `var` named like each of its
/// component binders loads, and is the same model as without those vars
/// once the renamed binders are read by their written names.
#[test]
fn a_composition_renames_every_component_binder_a_root_name_clashes_with() {
    let mut checked = 0;
    let mut skipped = Vec::new();
    for path in corpus() {
        let text = std::fs::read_to_string(&path).unwrap();
        // A root var needs the root to start a model of its own.
        if !text
            .lines()
            .any(|line| line.trim_start().starts_with("instance "))
            || !text.lines().any(|line| line.starts_with("model "))
        {
            continue;
        }
        let entry = path.to_string_lossy().into_owned();
        let Ok((_, flat, _)) = project::load_checked_model_written(&entry) else {
            skipped.push(relative(&path));
            continue;
        };
        let namespaces: Vec<&str> = text
            .lines()
            .filter_map(|line| {
                line.trim_start()
                    .strip_prefix("instance ")?
                    .split_whitespace()
                    .next()
            })
            .collect();
        let written: BTreeSet<&str> = text
            .split(|c: char| !(c.is_alphanumeric() || c == '_'))
            .collect();
        // The binders of the components: names the root file never writes,
        // and not already renamed into a namespace.
        let names: BTreeSet<String> = idealis_model::binders(&flat)
            .unwrap()
            .into_iter()
            .filter(|binder| {
                !binder.shadows
                    && !written.contains(binder.name.as_str())
                    && !namespaces
                        .iter()
                        .any(|namespace| binder.name.starts_with(&format!("{namespace}_")))
            })
            .map(|binder| binder.name)
            .collect();
        if names.is_empty() {
            continue;
        }
        // The variant sits elsewhere, so its relative paths become absolute.
        let directory = path.parent().unwrap().canonicalize().unwrap();
        let mut variant = String::new();
        for line in text.lines() {
            let mut parts = line.split('"');
            let mut rewritten = parts.next().unwrap_or_default().to_owned();
            for (index, part) in parts.enumerate() {
                rewritten.push('"');
                let relative = part.starts_with("./")
                    || part.starts_with("../")
                    || (!part.starts_with('/') && part.ends_with(".ideal"));
                if index % 2 == 0 && relative {
                    rewritten.push_str(&directory.join(part).to_string_lossy());
                } else {
                    rewritten.push_str(part);
                }
            }
            variant.push_str(&rewritten);
            variant.push('\n');
        }
        // The vars go inside the braces of the root model, which close on
        // the file's last line of its own.
        let close = variant
            .rfind("\n}\n")
            .unwrap_or_else(|| panic!("{}: no closing brace", path.display()))
            + 1;
        let vars: String = names
            .iter()
            .map(|name| format!("  var {name}: one Nat\n"))
            .collect();
        variant.insert_str(close, &vars);
        let target = std::env::temp_dir().join(format!(
            "idealis-binder-corpus-{}-{checked}.ideal",
            std::process::id()
        ));
        std::fs::write(&target, &variant).unwrap();
        let (_, clashing, _) = project::load_checked_model_written(&target.to_string_lossy())
            .unwrap_or_else(|error| panic!("{}: {error}\n{variant}", path.display()));
        // Compare the two models with each binder named by its position, so
        // that whatever name the lowering chose for it does not matter.
        let tag = fresh_tag(&[&clashing, &flat]);
        let mut shown = binders_by_position(&clashing, &tag);
        shown
            .relations
            .retain(|relation| !names.contains(&relation.name));
        assert_eq!(
            format!("{shown:?}"),
            format!("{:?}", binders_by_position(&flat, &tag)),
            "{}",
            path.display()
        );
        checked += 1;
    }
    assert_excluded(&skipped, SELECTS_A_MODEL);
    assert!(checked >= 5, "{checked} compositions");
}
