//! `idealis-check upgrade-header FILE [--indent]` writes a model of the form
//! before braces were required, `model NAME` followed by its declarations to
//! the end of the file, as `model NAME { … }`. Recorded inputs (evals) are
//! read through it; the parser itself requires the braces.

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
    command.arg("upgrade-header").arg(&path);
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
