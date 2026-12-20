//! `idealis-check upgrade FILE [--indent]` writes a model in the settled
//! grammar: `model NAME` followed by its declarations to the end of the file
//! (before braces were required) as `model NAME { … }`, `sig X` as
//! `entity X`, and `record X { … }` as `data X = { … }` (#326). Recorded
//! inputs (evals) are read through it; the parser rejects the old forms.

use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

/// A file of its own for each call, as the tests run in parallel.
fn file(source: &str) -> PathBuf {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let directory = std::env::temp_dir().join(format!(
        "idealis-upgrade-header-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&directory).unwrap();
    let path = directory.join("model.ideal");
    std::fs::write(&path, source).unwrap();
    path
}

fn upgrade(source: &str, indent: bool) -> String {
    let path = file(source);
    let mut command = Command::new(env!("CARGO_BIN_EXE_idealis-check"));
    command.arg("upgrade").arg(&path);
    if indent {
        command.arg("--indent");
    }
    let output = command.output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap()
}

fn check(source: &str) -> (bool, String) {
    let path = file(source);
    let output = Command::new(env!("CARGO_BIN_EXE_idealis-check"))
        .arg(&path)
        .output()
        .unwrap();
    (
        output.status.success(),
        String::from_utf8_lossy(&output.stdout).replace(&path.display().to_string(), "model.ideal")
            + &String::from_utf8_lossy(&output.stderr),
    )
}

const OLD: &str = "// A counter.
enum Mode = Up | Down
model Counter
var count: one Nat
init { count = 0 }
behavior inc() { guard { count < 2 } update { count = count + 1 } }
reachable Two { count = 2 }
scope Int = 0..2
";

#[test]
fn the_upgraded_model_keeps_every_position_of_the_old_one() {
    let upgraded = upgrade(OLD, false);
    assert_eq!(
        upgraded,
        OLD.replacen("model Counter", "model Counter {", 1) + "}\n"
    );
    for (old, new) in OLD.lines().zip(upgraded.lines()) {
        assert!(new.starts_with(old), "{old:?} became {new:?}");
    }
}

#[test]
fn an_indented_upgrade_writes_the_body_inside_the_braces() {
    assert_eq!(
        upgrade(OLD, true),
        "// A counter.
enum Mode = Up | Down
model Counter {
  var count: one Nat
  init { count = 0 }
  behavior inc() { guard { count < 2 } update { count = count + 1 } }
  reachable Two { count = 2 }
  scope Int = 0..2
}
"
    );
}

#[test]
fn the_checker_refuses_the_old_form_and_answers_the_upgraded_one() {
    let (accepted, message) = check(OLD);
    assert!(!accepted);
    assert!(message.contains("model Counter { … }"), "{message}");
    let (accepted, message) = check(&upgrade(OLD, true));
    assert!(accepted, "{message}");
    assert!(message.contains("Two"), "{message}");
}

#[test]
fn each_model_of_a_file_gets_its_braces() {
    let old = "enum Mode = On | Off\nmodel A\nvar a: one Mode\ninit { a = On }\nmodel B\nvar b: one Mode\ninit { b = Off }\n";
    assert_eq!(
        upgrade(old, true),
        "enum Mode = On | Off\nmodel A {\n  var a: one Mode\n  init { a = On }\n}\n\nmodel B {\n  var b: one Mode\n  init { b = Off }\n}\n"
    );
}

#[test]
fn a_braced_model_is_left_as_it_is() {
    let new = upgrade(OLD, true);
    assert_eq!(upgrade(&new, true), new);
}

/// The older spellings are rejected, and `upgrade` rewrites them without
/// moving anything else: `record X {` and `data X = {` have the same width,
/// and a `sig` in a comment or a string stays.
#[test]
fn upgrade_rewrites_the_older_spellings_of_entity_and_data() {
    let old = "model Ledger {
  // A sig of accounts.
  sig Account \"a sig of money\"
  record Entry { from: Account, to: Account }
  var log: lone Entry
  init { no log }
  behavior move(a: Account, b: Account) { update { log = Entry { from: a, to: b } } }
  reachable Moved { some log }
  scope Account = 2, steps = 2
}
";
    let (passed, output) = check(old);
    assert!(!passed);
    assert!(output.contains("write entity NAME"), "{output}");
    let new = upgrade(old, false);
    assert_eq!(
        new,
        old.replace("  sig Account", "  entity Account")
            .replace("record Entry {", "data Entry = {")
    );
    let (passed, output) = check(&new);
    assert!(passed, "{output}");
    // A file in the current spelling is kept as it is.
    assert_eq!(upgrade(&new, false), new);
}

/// `.model` was an older extension of the language (#326). It is an error
/// for a model and for a fragment of a project, so one extension names it.
#[test]
fn the_model_extension_is_an_error_for_files_and_fragments() {
    let directory = file("").parent().unwrap().to_owned();
    let model = directory.join("old.model");
    std::fs::write(&model, NEW_COUNTER).unwrap();
    let project = directory.join("old.project.ideal");
    std::fs::write(&project, "import \"./old.model\"\n").unwrap();
    for path in [&model, &project] {
        let output = Command::new(env!("CARGO_BIN_EXE_idealis-check"))
            .arg(path)
            .output()
            .unwrap();
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(!output.status.success(), "{}", path.display());
        assert!(
            stderr.contains(
                "old.model: the .model extension is no longer read; rename the file to .ideal"
            ),
            "{stderr}"
        );
    }
}

/// JSON projects and component descriptors were the older form of a
/// `.ideal` composition (#326): each is an error that names its replacement.
#[test]
fn json_projects_and_component_descriptors_are_errors() {
    let directory = file("").parent().unwrap().to_owned();
    std::fs::write(directory.join("json.ideal"), NEW_COUNTER).unwrap();
    for name in [
        "json.project.json",
        "json.rmodel.json",
        "json.component.json",
    ] {
        let path = directory.join(name);
        std::fs::write(&path, r#"{"fragments":["json.ideal"]}"#).unwrap();
        let output = Command::new(env!("CARGO_BIN_EXE_idealis-check"))
            .arg(&path)
            .output()
            .unwrap();
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(2), "{name}: {stderr}");
        assert!(
            stderr.contains(&format!(
                "{name}: JSON projects and component descriptors are no longer read; \
                 write the project in .ideal with import, export model, instance and connect"
            )),
            "{stderr}"
        );
    }
    let output = Command::new(env!("CARGO_BIN_EXE_idealis-check"))
        .args(["component", "json.component.json"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2));
    assert!(
        String::from_utf8_lossy(&output.stderr)
            .contains("component descriptors are no longer read")
    );
}

const NEW_COUNTER: &str = "model Counter {
  var count: one Nat
  init { count = 0 }
  behavior inc() { guard { count < 2 } update { count = count + 1 } }
  reachable Two { count = 2 }
  scope Int = 0..2
}
";

#[test]
fn specifications_and_models_use_separate_file_kinds() {
    let directory = file("").parent().unwrap().to_owned();
    let specification = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/law-examples/library/library.spec.ideal"
    ))
    .unwrap();
    let run = |args: &[&str]| {
        let output = Command::new(env!("CARGO_BIN_EXE_idealis-check"))
            .args(args)
            .current_dir(&directory)
            .output()
            .unwrap();
        (
            output.status.code(),
            String::from_utf8_lossy(&output.stderr).into_owned(),
        )
    };

    std::fs::write(directory.join("library.spec.ideal"), &specification).unwrap();
    let (code, stderr) = run(&["spec-compile", "library.spec.ideal"]);
    assert_eq!(code, Some(0), "{stderr}");

    std::fs::write(directory.join("library.ideal"), &specification).unwrap();
    let (code, stderr) = run(&["spec-compile", "library.ideal"]);
    assert_ne!(code, Some(0));
    assert!(
        stderr.contains("a specification or vocabulary is a .spec.ideal file; rename it"),
        "{stderr}"
    );
    let (code, stderr) = run(&["library.ideal"]);
    assert_eq!(code, Some(2));
    assert!(
        stderr.contains("a specification is not a model: write it in a .spec.ideal file"),
        "{stderr}"
    );

    std::fs::write(directory.join("counter.spec.ideal"), NEW_COUNTER).unwrap();
    let (code, stderr) = run(&["counter.spec.ideal"]);
    assert_eq!(code, Some(2));
    assert!(
        stderr.contains(
            "counter.spec.ideal: a .spec.ideal file is a specification or vocabulary, \
             not a model; spec-check reads it"
        ),
        "{stderr}"
    );
}
