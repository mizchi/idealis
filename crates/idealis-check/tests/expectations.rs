//! A property's expected verdict, written with `expect` or left to the
//! default, decides the exit code of a plain run (plan 0164).
use std::process::{Command, Output};

const MODEL: &str = "model Expect {
  enum User = U1 | U2
  var seen: set User
  init { no seen }
  behavior see(u: User) { update { seen = seen + u } }
  invariant Few EXPECT_FEW { lone seen }
  reachable Both { seen = U1 + U2 }
  scope steps = 3
}\n";

fn check(source: &str, extra: &[&str]) -> Output {
    let directory = std::env::temp_dir().join(format!("idealis-expect-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let path = directory.join(format!("{}.ideal", source.len() + extra.len()));
    std::fs::write(&path, source).unwrap();
    Command::new(env!("CARGO_BIN_EXE_idealis-check"))
        .arg(&path)
        .args(extra)
        .output()
        .unwrap()
}

#[test]
fn a_violated_invariant_without_expect_fails_the_run() {
    let output = check(&MODEL.replace(" EXPECT_FEW", ""), &[]);
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(error.contains("Few: expected holds"), "{error}");
}

#[test]
fn an_expected_violation_passes() {
    let output = check(&MODEL.replace("EXPECT_FEW", "expect violated"), &[]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
}

#[test]
fn an_unmet_expectation_of_unreachability_fails() {
    let source = MODEL
        .replace("EXPECT_FEW", "expect violated")
        .replace("reachable Both {", "reachable Both expect unreachable {");
    let output = check(&source, &["--checker", "rprob"]);
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(String::from_utf8_lossy(&output.stderr).contains("Both: expected unreachable"));
}

#[test]
fn the_command_line_expectation_overrides_the_model() {
    let source = MODEL.replace(" EXPECT_FEW", "");
    let output = check(&source, &["--question", "Few", "--expect", "violated"]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
}

#[test]
fn a_property_without_a_complete_answer_does_not_pass() {
    let source = MODEL.replace("EXPECT_FEW", "expect violated");
    let output = check(&source, &["--max-states", "1"]);
    assert_eq!(output.status.code(), Some(3), "{output:?}");
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("no definitive"),
        "{output:?}"
    );
}
