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

fn corpus() -> Vec<PathBuf> {
    fn walk(directory: &Path, files: &mut Vec<PathBuf>) {
        let Ok(entries) = std::fs::read_dir(directory) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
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

fn is_composition(text: &str) -> bool {
    text.lines().any(|line| {
        ["instance ", "import ", "export "]
            .iter()
            .any(|word| line.starts_with(word))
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

#[test]
fn renaming_every_binder_the_parser_reports_keeps_the_model() {
    let mut checked = 0;
    let mut renamed = 0;
    for path in corpus() {
        let text = std::fs::read_to_string(&path).unwrap();
        if is_composition(&text) || text.contains("_zq") {
            continue;
        }
        let Ok(original) = idealis_model::parse_located(&text) else {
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
        let changed = replace(&text, &spans, |name| format!("{name}_zq"));
        let model = idealis_model::parse_located(&changed).unwrap_or_else(|error| {
            panic!("{}: renamed binders: {error:?}\n{changed}", path.display())
        });
        assert_eq!(
            format!("{:?}", model.model).replace("_zq\"", "\""),
            format!("{:?}", original.model),
            "{}",
            path.display()
        );
        checked += 1;
        renamed += binders.len();
    }
    assert!(checked > 150, "{checked} models");
    assert!(renamed > 400, "{renamed} binders");
}

/// Each composition of the corpus with a root `var` named like each of its
/// component binders loads, and is the same model as without those vars
/// once the renamed binders are read by their written names.
#[test]
fn a_composition_renames_every_component_binder_a_root_name_clashes_with() {
    let mut checked = 0;
    for path in corpus() {
        let text = std::fs::read_to_string(&path).unwrap();
        // A root var needs the root to start a model of its own.
        if !text.lines().any(|line| line.starts_with("instance "))
            || !text.lines().any(|line| line.starts_with("model "))
        {
            continue;
        }
        let entry = path.to_string_lossy().into_owned();
        let Ok((original, flat, _)) = project::load_checked_model_written(&entry) else {
            continue;
        };
        let namespaces: Vec<&str> = text
            .lines()
            .filter_map(|line| line.strip_prefix("instance ")?.split_whitespace().next())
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
        for name in &names {
            variant.push_str(&format!("var {name}: one Nat\n"));
        }
        let target = std::env::temp_dir().join(format!(
            "idealis-binder-corpus-{}-{checked}.ideal",
            std::process::id()
        ));
        std::fs::write(&target, &variant).unwrap();
        let (clashing, _, _) = project::load_checked_model_written(&target.to_string_lossy())
            .unwrap_or_else(|error| panic!("{}: {error}\n{variant}", path.display()));
        let mut clashing = clashing.into_model();
        clashing
            .relations
            .retain(|relation| !names.contains(&relation.name));
        clashing.written_parameters.clear();
        // Read each renamed binder by its written name.
        let mut shown = format!("{clashing:?}");
        let mut original = original.into_model();
        original.written_parameters.clear();
        let mut expected = format!("{original:?}");
        for name in &names {
            for namespace in &namespaces {
                let lowered = format!("\"{namespace}_{name}\"");
                let plain = format!("\"{name}\"");
                shown = shown.replace(&lowered, &plain);
                expected = expected.replace(&lowered, &plain);
            }
        }
        assert_eq!(shown, expected, "{}", path.display());
        checked += 1;
    }
    assert!(checked >= 5, "{checked} compositions");
}
