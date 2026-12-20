//! Generated Rust bindings of a model with configs (#315). The types serve
//! every config whose scope gives the sigs the same atoms: `CONFIGS` lists
//! them, `conformance_in` checks an implementation against any of them, and
//! `conformance()` checks the config `--config` names.
use idealis_check::conform::{Budget, Status};
use std::path::{Path, PathBuf};
use std::process::Command;

#[rustfmt::skip]
#[path = "generated/limit.rs"]
mod limit;

#[rustfmt::skip]
#[path = "generated/reserved_names.rs"]
mod reserved_names;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn fixture(name: &str) -> String {
    root()
        .join("fixtures/configs")
        .join(name)
        .to_string_lossy()
        .into_owned()
}

fn generate(model: &str, config: Option<&str>) -> (Option<i32>, String, String) {
    let mut args = vec!["generate", model, "rust"];
    if let Some(config) = config {
        args.extend(["--config", config]);
    }
    let output = Command::new(env!("CARGO_BIN_EXE_idealis-check"))
        .args(args)
        .output()
        .unwrap();
    (
        output.status.code(),
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}

/// A counter up to its config's limit, or, with `FIXED > 0`, up to `FIXED`
/// whatever the config says: the fault a test of one config cannot see.
struct Counter<const FIXED: u64> {
    n: u64,
    limit: u64,
}

impl<const FIXED: u64> limit::Limit for Counter<FIXED> {
    fn new(config: &limit::Config) -> Self {
        Self {
            n: 0,
            limit: if FIXED == 0 { config.limit } else { FIXED },
        }
    }

    fn state(&self) -> limit::State {
        limit::State { n: self.n }
    }

    fn inc(&mut self) -> bool {
        if self.n >= self.limit {
            return false;
        }
        self.n += 1;
        true
    }
}

#[test]
fn the_generated_bindings_are_current() {
    let (code, generated, stderr) = generate(&fixture("limit.ideal"), Some("small"));
    assert_eq!(code, Some(0), "{stderr}");
    assert_eq!(
        generated,
        include_str!("generated/limit.rs"),
        "regenerate tests/generated/limit.rs"
    );
}

#[test]
fn conformance_in_checks_each_config_of_the_model() {
    assert_eq!(limit::CONFIGS, ["small", "large"]);
    let budget = Budget::default();
    for config in limit::CONFIGS {
        let report = limit::conformance_in::<Counter<0>>(config, budget);
        assert_eq!(report.status, Status::Matched, "{config}: {report:?}");
        assert!(report.transitions > 0, "{config}: {report:?}");
    }
    // A limit fixed at 1 is right for small only.
    let report = limit::conformance_in::<Counter<1>>("small", budget);
    assert_eq!(report.status, Status::Matched, "{report:?}");
    let report = limit::conformance_in::<Counter<1>>("large", budget);
    assert_eq!(report.status, Status::Mismatch, "{report:?}");
    assert!(report.failure.is_some(), "{report:?}");
    // `conformance()` checks the config the bindings were generated for.
    let report = limit::conformance::<Counter<1>>(budget);
    assert_eq!(report.status, Status::Matched, "{report:?}");
}

#[test]
fn a_config_the_bindings_do_not_serve_is_an_error_not_a_match() {
    let report = limit::conformance_in::<Counter<0>>("huge", Budget::default());
    assert_eq!(report.status, Status::Error, "{report:?}");
    assert_eq!(report.calls, 0, "{report:?}");
    let detail = report.detail.unwrap();
    assert!(
        detail.contains("huge") && detail.contains("small, large"),
        "{detail}"
    );
}

/// `frequency-cap` sizes `Handler` at 2 in naive and atomic and at 3 in
/// bound, so the types of one do not serve the other.
#[test]
fn configs_whose_atoms_differ_are_left_out() {
    let path = fixture("frequency-cap.ideal");
    for (config, served) in [
        ("atomic", r#"&["naive", "atomic"]"#),
        ("naive", r#"&["naive", "atomic"]"#),
        ("bound", r#"&["bound"]"#),
    ] {
        let (code, generated, stderr) = generate(&path, Some(config));
        assert_eq!(code, Some(0), "{config}: {stderr}");
        assert!(
            generated.contains(&format!("pub const CONFIGS: &[&str] = {served};")),
            "{config}: {generated}"
        );
        assert!(
            generated.contains(&format!("conformance_in::<I>({config:?}, budget)")),
            "{config}: {generated}"
        );
    }
}

#[test]
fn without_config_every_config_must_have_the_same_types() {
    // The same bindings, without a default config to check.
    let (code, generated, stderr) = generate(&fixture("limit.ideal"), None);
    assert_eq!(code, Some(0), "{stderr}");
    let configured = include_str!("generated/limit.rs");
    assert!(configured.starts_with(&generated), "{generated}");
    assert!(generated.contains("pub fn conformance_in<"), "{generated}");
    assert!(!generated.contains("pub fn conformance<"), "{generated}");
    assert!(
        configured[generated.len()..].contains("pub fn conformance<"),
        "{configured}"
    );

    let (code, generated, stderr) = generate(&fixture("frequency-cap.ideal"), None);
    assert_eq!(code, Some(2), "{generated}{stderr}");
    assert!(
        stderr.contains("the types of bound differ from those of naive")
            && stderr.contains("choose one with --config NAME"),
        "{stderr}"
    );
}

/// The picks of `reserved-names`, up to the config's cap, or, with
/// `FIXED > 0`, up to `FIXED`.
struct Picks<const FIXED: u64> {
    cap: u64,
    picked: std::collections::BTreeSet<reserved_names::__idealis_CONFIGS>,
    marked: std::collections::BTreeSet<reserved_names::__idealis_conformance_in>,
}

impl<const FIXED: u64> reserved_names::Reserved for Picks<FIXED> {
    fn new(config: &reserved_names::Config) -> Self {
        Self {
            cap: if FIXED == 0 { config.cap } else { FIXED },
            picked: Default::default(),
            marked: Default::default(),
        }
    }

    fn state(&self) -> reserved_names::State {
        reserved_names::State {
            picked: self.picked.clone(),
            marked: self.marked.clone(),
        }
    }

    fn pick(&mut self, c: reserved_names::__idealis_CONFIGS) -> bool {
        if self.picked.len() as u64 >= self.cap || self.picked.contains(&c) {
            return false;
        }
        self.picked.insert(c);
        true
    }

    fn mark(&mut self, m: reserved_names::__idealis_conformance_in) -> bool {
        self.marked.insert(m);
        true
    }
}

/// A entity may be named like an item the bindings define for configs: its
/// type is renamed and its atoms keep their names.
#[test]
fn sigs_named_like_the_config_items_are_renamed() {
    let (code, generated, stderr) = generate(&fixture("reserved-names.ideal"), Some("small"));
    assert_eq!(code, Some(0), "{stderr}");
    assert_eq!(
        generated,
        include_str!("generated/reserved_names.rs"),
        "regenerate tests/generated/reserved_names.rs"
    );
    assert_eq!(reserved_names::CONFIGS, ["small", "large"]);
    assert_eq!(reserved_names::__idealis_CONFIGS::ALL.len(), 2);
    let budget = Budget::default();
    for config in reserved_names::CONFIGS {
        let report = reserved_names::conformance_in::<Picks<0>>(config, budget);
        assert_eq!(report.status, Status::Matched, "{config}: {report:?}");
        assert!(report.transitions > 0, "{config}: {report:?}");
    }
    let report = reserved_names::conformance_in::<Picks<2>>("small", budget);
    assert_eq!(report.status, Status::Mismatch, "{report:?}");
}

/// Without `CONFIGS` and `conformance_in` in the bindings, nothing collides
/// and the sorts keep the names they had before the config API.
#[test]
fn without_the_config_api_the_sorts_keep_their_names() {
    let source = std::fs::read_to_string(fixture("reserved-names.ideal")).unwrap();
    let plain: String = source
        .lines()
        .filter(|line| !line.starts_with("config "))
        .map(|line| format!("{line}\n"))
        .collect();
    let model = idealis_model::parse(&plain).unwrap();
    for generated in [
        idealis_model::bindings::rust(&model, &plain),
        idealis_model::bindings::rust_api(&model),
    ] {
        assert!(
            generated.contains("pub struct CONFIGS(pub u8);")
                && generated.contains("pub struct conformance_in(pub u8);")
                && generated.contains("fn pick(&mut self, c: CONFIGS) -> bool;"),
            "{generated}"
        );
        assert!(!generated.contains("__idealis_"), "{generated}");
        assert!(!generated.contains("pub const CONFIGS"), "{generated}");
    }
}
