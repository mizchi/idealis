//! Every model kept in the repository (examples, fixtures, spec) runs through
//! a plain `idealis-check MODEL` with the exit code recorded here: 0 when each
//! property meets its expected verdict, 2 for files that are not standalone
//! models (components, fragments, specifications, vocabularies), and the few
//! listed exceptions. A change that stops a model from loading, or changes a
//! verdict against its `expect`, fails here even when no other test uses that
//! model (as `behavior connect(…)` did in #225).
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;

const ROOTS: &[&str] = &["examples", "fixtures", "spec"];

/// Files that are parts of a composition, fragments, specifications or
/// vocabularies: they do not load as a model on their own (exit 2).
const NOT_STANDALONE: &[&str] = &[
    "examples/model-patterns/browser/history.ideal",
    "examples/model-patterns/fifo/mailbox.ideal",
    "examples/model-patterns/library-membership/delivery.ideal",
    "examples/model-patterns/library-membership/dictionary.ideal",
    "examples/model-patterns/library-membership/eligibility-interface.ideal",
    "examples/model-patterns/library-membership/library.component.ideal",
    "examples/model-patterns/library-membership/library.ideal",
    "examples/model-patterns/library-membership/membership.component.ideal",
    "examples/model-patterns/library-membership/membership.ideal",
    "examples/model-patterns/library-membership/system.ideal",
    "examples/model-patterns/library-membership/types.ideal",
    "examples/model-patterns/object-store/single-key.ideal",
    "examples/model-patterns/offline-merge/handoff/delivery.ideal",
    "examples/model-patterns/offline-merge/handoff/storage.ideal",
    "examples/model-patterns/offline-merge/two-stores/contract.ideal",
    "examples/model-patterns/offline-merge/two-stores/delivery-harness.ideal",
    "examples/model-patterns/offline-merge/two-stores/delivery.component.ideal",
    "examples/model-patterns/offline-merge/two-stores/delivery.ideal",
    "examples/model-patterns/offline-merge/two-stores/receipt-interface.ideal",
    "examples/model-patterns/offline-merge/two-stores/request-types.ideal",
    "examples/model-patterns/offline-merge/two-stores/storage.component.ideal",
    "examples/model-patterns/offline-merge/two-stores/storage.ideal",
    "examples/model-patterns/worker-locks/ordered.ideal",
    "examples/model-patterns/worker-locks/reversed.ideal",
    "examples/model-patterns/worker-microblog/consumer.component.ideal",
    "examples/model-patterns/worker-microblog/consumer.ideal",
    "examples/model-patterns/worker-microblog/delivery.ideal",
    "examples/model-patterns/worker-microblog/posts.component.ideal",
    "examples/model-patterns/worker-microblog/posts.ideal",
    "examples/model-patterns/worker-microblog/public.ideal",
    "examples/model-patterns/worker-microblog/queue.component.ideal",
    "examples/model-patterns/worker-microblog/queue.ideal",
    "examples/model-patterns/worker-microblog/relay.component.ideal",
    "examples/model-patterns/worker-microblog/relay.ideal",
    "examples/model-patterns/worker-microblog/spec.ideal",
    "examples/model-patterns/worker-microblog/system.ideal",
    "examples/model-patterns/worker-microblog/timeline.component.ideal",
    "examples/model-patterns/worker-microblog/timeline.ideal",
    "examples/model-patterns/worker-microblog/types.ideal",
    "examples/model-patterns/worker-microblog/users.component.ideal",
    "examples/model-patterns/worker-microblog/users.ideal",
    "fixtures/composition/binder-names/owners.ideal",
    "fixtures/composition/counters/counter.ideal",
    "fixtures/composition/counters/types.ideal",
    "fixtures/composition/stores/delivery.ideal",
    "fixtures/composition/stores/storage.ideal",
    "fixtures/composition/stores/types.ideal",
    "fixtures/configs/composition/counter.ideal",
    "fixtures/constants/composition/counter.ideal",
    "fixtures/guard-let/composition/cap-expanded.ideal",
    "fixtures/guard-let/composition/cap.ideal",
    "fixtures/includes/alternatives/composition/cap.ideal",
    "fixtures/includes/alternatives/composition/log.ideal",
    "fixtures/includes/composition/cap.ideal",
    "fixtures/includes/steps/log.ideal",
    "fixtures/law-examples/library/spec.ideal",
    "fixtures/named-members/composed/reader.ideal",
    "fixtures/named-members/composed/types.ideal",
    "fixtures/rcheck/linked/raft/domain.model",
    "fixtures/rcheck/linked/raft/election.model",
    "fixtures/rcheck/linked/withdrawal/domain.model",
    "fixtures/rcheck/linked/withdrawal/withdrawal.model",
    "spec/toolchain.ideal",
];

/// Models whose plain run is expected to exit with another code.
const OTHER_EXITS: &[(&str, i32)] = &[
    // Leaves the integer scope on purpose (scope witness fixture), so its
    // declarations have no definite answer.
    ("fixtures/rcheck/feed-scope.model", 3),
    // A parameter domain that may leave the integer scope (#321): every
    // checker refuses it, so no checker answers.
    ("fixtures/set-domain/outside-scope.ideal", 2),
    // A config forgets to pin a const on purpose (#319): loading fails.
    ("fixtures/constants/unpinned.ideal", 2),
    // The composition shares a property with its sibling, where it holds
    // (direct) or is reachable (reversed), and is the intended
    // counterexample here; a composition cannot restate an imported
    // property's expected verdict (plan 0164 S5).
    (
        "examples/model-patterns/library-membership/notification.project.ideal",
        1,
    ),
    (
        "examples/model-patterns/worker-locks/ordered.project.ideal",
        1,
    ),
    // Choose from an empty set on purpose: an evaluation error, as in TLC,
    // which a run reports as a failed checker, never as a verdict.
    ("fixtures/choose/empty-property.ideal", 2),
    ("fixtures/choose/empty-update.ideal", 2),
    ("fixtures/choose/order-arguments.ideal", 2),
    ("fixtures/choose/order-derive.ideal", 2),
    ("fixtures/choose/order-guard-let.ideal", 2),
    ("fixtures/choose/order-update-let.ideal", 2),
    ("fixtures/choose/order-update.ideal", 2),
    ("fixtures/choose/verify-eventually.ideal", 2),
    ("fixtures/choose/verify-invariant.ideal", 2),
    // `snap ++ w -> current` with a possibly empty `current` is rejected on
    // purpose, pointing to the row assignment `snap[w] = current` (#318).
    ("fixtures/row-assignment/trap.ideal", 2),
];

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The model files under `directory`. A directory or entry that cannot be
/// read is an error, so an unreadable tree cannot drop models from the gate.
fn models(directory: &Path, out: &mut Vec<PathBuf>) -> std::io::Result<()> {
    let with_path = |error: std::io::Error| {
        std::io::Error::new(error.kind(), format!("{}: {error}", directory.display()))
    };
    for entry in std::fs::read_dir(directory).map_err(with_path)? {
        let entry = entry.map_err(with_path)?;
        let path = entry.path();
        if entry.file_type().map_err(with_path)?.is_dir() {
            if !matches!(entry.file_name().to_str(), Some("target" | "node_modules")) {
                models(&path, out)?;
            }
        } else if path
            .extension()
            .is_some_and(|extension| extension == "ideal" || extension == "model")
        {
            out.push(path);
        }
    }
    Ok(())
}

#[test]
fn every_kept_model_exits_as_recorded() {
    let root = root().canonicalize().unwrap();
    let mut paths = Vec::new();
    for directory in ROOTS {
        models(&root.join(directory), &mut paths).unwrap_or_else(|error| panic!("{error}"));
    }
    paths.sort();
    let mut expected: BTreeMap<String, i32> = NOT_STANDALONE
        .iter()
        .map(|name| ((*name).to_owned(), 2))
        .chain(
            OTHER_EXITS
                .iter()
                .map(|&(name, code)| (name.to_owned(), code)),
        )
        .collect();
    let names: Vec<String> = paths
        .iter()
        .map(|path| {
            path.strip_prefix(&root)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/")
        })
        .collect();
    assert!(names.len() > 200, "found only {} models", names.len());

    let workers = std::thread::available_parallelism().map_or(4, usize::from);
    let chunks: Vec<Vec<String>> = names
        .chunks(names.len().div_ceil(workers))
        .map(<[String]>::to_vec)
        .collect();
    let results: Vec<(String, i32, String)> = std::thread::scope(|scope| {
        let handles: Vec<_> = chunks
            .into_iter()
            .map(|chunk| {
                let root = &root;
                scope.spawn(move || {
                    chunk
                        .into_iter()
                        .map(|name| {
                            let output = Command::new(env!("CARGO_BIN_EXE_idealis-check"))
                                .arg(&name)
                                .current_dir(root)
                                .output()
                                .unwrap();
                            let stderr = String::from_utf8_lossy(&output.stderr);
                            let first = stderr.lines().next().unwrap_or_default().to_owned();
                            (name, output.status.code().unwrap_or(-1), first)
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

    let mut problems = Vec::new();
    for (name, code, stderr) in results {
        let want = expected.remove(&name).unwrap_or(0);
        if code != want {
            problems.push(format!("{name}: exit {code}, recorded {want}: {stderr}"));
        }
    }
    for name in expected.keys() {
        problems.push(format!("{name}: recorded but not found"));
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}
