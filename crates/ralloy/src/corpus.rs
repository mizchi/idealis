//! The Alloy corpus (`tests/alloy`) for the unit tests that compare backends.
use crate::Model;
use std::collections::BTreeMap;
use std::path::Path;

/// A corpus model, with Alloy's `util` modules when it opens one of them.
pub(crate) fn model(path: &Path) -> Model {
    let source = std::fs::read_to_string(path).unwrap();
    let mut modules = BTreeMap::new();
    if source.contains("open util/") {
        let util = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/alloy/upstream/util");
        for entry in std::fs::read_dir(util).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().is_some_and(|extension| extension == "als") {
                let name = path.file_stem().unwrap().to_string_lossy().into_owned();
                modules.insert(
                    format!("util/{name}"),
                    std::fs::read_to_string(&path).unwrap(),
                );
            }
        }
    }
    Model::parse_with_modules(&source, &modules).unwrap()
}
