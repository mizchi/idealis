//! `idealis-check fmt [--check] FILE… | -`: the indentation of a source by
//! its brackets, two spaces a level.

use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};

fn fmt(source: &str) -> String {
    let mut child = Command::new(env!("CARGO_BIN_EXE_idealis-check"))
        .args(["fmt", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(source.as_bytes())
        .unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap()
}

fn file(source: &str) -> PathBuf {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let directory = std::env::temp_dir().join(format!(
        "idealis-fmt-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&directory).unwrap();
    let path = directory.join("model.ideal");
    std::fs::write(&path, source).unwrap();
    path
}

#[test]
fn each_bracket_indents_its_contents_one_level() {
    assert_eq!(
        fmt("model Counter {
var count: one Nat
      init { count = 0 }
behavior inc() {
guard { count < 2 }
    update {
count = count + 1
}
}
}
"),
        "model Counter {
  var count: one Nat
  init { count = 0 }
  behavior inc() {
    guard { count < 2 }
    update {
      count = count + 1
    }
  }
}
"
    );
}

#[test]
fn brackets_opened_on_one_line_indent_one_level() {
    assert_eq!(
        fmt("update {
saved = saved ++ (worker -> Checkpoint {
pending: 1,
retries: 2
})
}"),
        "update {
  saved = saved ++ (worker -> Checkpoint {
    pending: 1,
    retries: 2
  })
}"
    );
}

#[test]
fn a_line_that_closes_a_condition_keeps_the_place_of_its_if() {
    assert_eq!(
        fmt("update {
if { a = 1
and b = 2 } then {
x = 1
}
}"),
        "update {
  if { a = 1
    and b = 2 } then {
    x = 1
  }
}"
    );
}

#[test]
fn a_continued_line_keeps_its_distance_from_the_statement() {
    assert_eq!(
        fmt("model M {
      invariant I {
            all o: Order |
              is(o.p, Done) implies
                o.n = 1
      }
    leads_to L with { weak finish(*) }
      { a } { b }
 decision = if { no m } then Ready else
            if { some m } then Expired else Fetching
  (x = 1) and
  (y = 2)
}"),
        "model M {
  invariant I {
    all o: Order |
      is(o.p, Done) implies
        o.n = 1
  }
  leads_to L with { weak finish(*) }
    { a } { b }
  decision = if { no m } then Ready else
             if { some m } then Expired else Fetching
  (x = 1) and
  (y = 2)
}"
    );
}

#[test]
fn comments_follow_the_level_and_block_strings_are_kept() {
    let source = "model M {
// a comment
description = {
en: \"\"\"First line
   kept as written\"\"\",
}
}";
    assert_eq!(
        fmt(source),
        "model M {
  // a comment
  description = {
    en: \"\"\"First line
   kept as written\"\"\",
  }
}"
    );
}

#[test]
fn formatting_twice_changes_nothing() {
    let once = fmt("model M {\nvar x: one Nat\n  init { x = 0 }\n}\n");
    assert_eq!(fmt(&once), once);
}

#[test]
fn check_names_the_files_that_fmt_would_change() {
    let formatted = file("model M {\n  var x: one Nat\n}\n");
    let unformatted = file("model M {\nvar x: one Nat\n}\n");
    let output = Command::new(env!("CARGO_BIN_EXE_idealis-check"))
        .args(["fmt", "--check"])
        .arg(&formatted)
        .arg(&unformatted)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert!(stdout.contains(unformatted.to_str().unwrap()), "{stdout}");
    assert!(!stdout.contains(formatted.to_str().unwrap()), "{stdout}");
    // Without --check the file is rewritten.
    let status = Command::new(env!("CARGO_BIN_EXE_idealis-check"))
        .arg("fmt")
        .arg(&unformatted)
        .status()
        .unwrap();
    assert!(status.success());
    assert_eq!(
        std::fs::read_to_string(&unformatted).unwrap(),
        "model M {\n  var x: one Nat\n}\n"
    );
}

#[test]
fn an_else_after_a_closed_block_lines_up_with_its_if() {
    assert_eq!(
        fmt("update {
if { a } then { x = 1 }
else {
x = 2
}
}"),
        "update {
  if { a } then { x = 1 }
  else {
    x = 2
  }
}"
    );
}

#[test]
fn the_lines_of_a_text_after_its_field_keep_their_place() {
    let source = "rule #r {
  text = {
    en:
      #|First line.
      #|Second line.
    ja:
      #|一行目。
  }
}";
    assert_eq!(fmt(source), source);
}

/// The bindings and the value of a `derive` (#393) have no brackets around
/// them, so they keep their distance from it.
#[test]
fn the_bindings_of_a_derive_stay_under_it() {
    let formatted = "model M {
  var n: one Nat
  derive f(k: Int) =
    let m = k + 1
    let set = select(
      s: Slot | s.next > m
    )
    if { m > 2 } then m
    else #set
  derive g = let m = n
    m * m
  behavior go() {
    update { n = f(1) }
  }
}
";
    assert_eq!(fmt(formatted), formatted);
    let shifted: String = formatted
        .lines()
        .map(|line| format!("   {line}\n"))
        .collect();
    assert_eq!(fmt(&shifted), formatted);
    // A declaration after it does not belong to it, however it is indented.
    assert_eq!(
        fmt("model M {
derive f =
    let m = 1
    m
      invariant I { f = 1 }
}
"),
        "model M {
  derive f =
      let m = 1
      m
  invariant I { f = 1 }
}
"
    );
}
