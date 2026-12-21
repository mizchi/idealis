//! `instance west = Counter expect { WithinCap violated }` states the
//! verdict a component's property takes under this wiring (plan 0172, the
//! user's decision), next to the line that decides it.

use std::path::PathBuf;
use std::process::Command;

const COUNTER: &str = include_str!("../../../fixtures/configs/composition/counter.ideal");

fn system(west: &str, counter: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "idealis-instance-expect-{}-{}",
        std::process::id(),
        west.len() + counter.len()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("counter.ideal"), counter).unwrap();
    let text = format!(
        "model Counters {{
  import {{ Counter }} from \"./counter.ideal\"
  const cap: one Nat
  const on: one Bool
  const off: one Bool
  fact {{ cap = 1, on = true, off = false }}
  instance east = Counter
  {west}
  connect east.cap <- cap
  connect east.strict <- on
  connect west.cap <- cap
  connect west.strict <- off
  scope Int = 0..3
}}
"
    );
    let path = dir.join("system.ideal");
    std::fs::write(&path, text).unwrap();
    path
}

fn run(path: &PathBuf) -> (Option<i32>, String, String) {
    let output = Command::new(env!("CARGO_BIN_EXE_idealis-check"))
        .arg(path)
        .args(["--checker", "reference"])
        .output()
        .unwrap();
    (
        output.status.code(),
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}

fn verdict(stdout: &str, question: &str) -> String {
    let answers: serde_json::Value = serde_json::from_str(stdout).unwrap();
    answers
        .as_array()
        .unwrap()
        .iter()
        .find(|answer| answer["question"] == question)
        .unwrap_or_else(|| panic!("{question} in {stdout}"))["answers"][0]["verdict"]
        .as_str()
        .unwrap()
        .to_owned()
}

#[test]
fn an_instance_states_the_verdict_its_wiring_gives_a_component_property() {
    let (code, stdout, stderr) = run(&system("instance west = Counter", COUNTER));
    assert_eq!(code, Some(1), "{stderr}");
    assert_eq!(verdict(&stdout, "west_WithinCap"), "violated");

    let (code, stdout, stderr) = run(&system(
        "instance west = Counter expect { WithinCap violated }",
        COUNTER,
    ));
    assert_eq!(code, Some(0), "{stderr}");
    assert_eq!(verdict(&stdout, "west_WithinCap"), "violated");
    assert_eq!(verdict(&stdout, "east_WithinCap"), "holds");
}

#[test]
fn an_instance_expectation_names_a_property_the_component_leaves_open() {
    let (code, _, stderr) = run(&system(
        "instance west = Counter expect { WithinCaps violated }",
        COUNTER,
    ));
    assert_eq!(code, Some(2), "{stderr}");
    assert!(
        stderr.contains("Counter has no property WithinCaps"),
        "{stderr}"
    );

    let written = COUNTER.replace(
        "invariant WithinCap {",
        "invariant WithinCap expect holds {",
    );
    let (code, _, stderr) = run(&system(
        "instance west = Counter expect { WithinCap violated }",
        &written,
    ));
    assert_eq!(code, Some(2), "{stderr}");
    assert!(
        stderr.contains("Counter writes expect for WithinCap; write it in one place"),
        "{stderr}"
    );
}
