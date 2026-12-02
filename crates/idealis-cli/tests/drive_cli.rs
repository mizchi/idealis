use std::process::Command;

const MODEL: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/stdio-driver/counter.json"
);
const DRIVER: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/drivers/counter.pl");

struct Run {
    code: Option<i32>,
    stdout: String,
    stderr: String,
}

fn drive(args: &[&str], env: &[(&str, &str)]) -> Run {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_idealis"));
    cmd.arg("drive")
        .arg("--model")
        .arg(MODEL)
        .args(args)
        .args(["--", "perl", DRIVER]);
    cmd.env_remove("IDEALIS_EXAMPLE_BUG")
        .env_remove("IDEALIS_DRIVER_FAIL");
    for (k, v) in env {
        cmd.env(k, v);
    }
    let out = cmd.output().unwrap();
    Run {
        code: out.status.code(),
        stdout: String::from_utf8_lossy(&out.stdout).into(),
        stderr: String::from_utf8_lossy(&out.stderr).into(),
    }
}

fn report(r: &Run) -> serde_json::Value {
    serde_json::from_str(&r.stdout)
        .unwrap_or_else(|e| panic!("stdout is not JSON ({e}): {}\n{}", r.stdout, r.stderr))
}

fn actions(case: &serde_json::Value) -> Vec<String> {
    case["actions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a["value"].as_str().unwrap().to_string())
        .collect()
}

#[test]
fn edge_cover_matches_a_correct_driver() {
    let r = drive(&[], &[]);
    assert_eq!(r.code, Some(0), "{}{}", r.stdout, r.stderr);
    let rep = report(&r);
    assert_eq!(rep["status"], "matched");
    assert_eq!(rep["mode"], "edge-cover");
    assert_eq!(rep["cases"], 10, "one path per transition");
}

#[test]
fn edge_cover_reports_the_first_mismatch_of_a_buggy_driver() {
    let r = drive(&[], &[("IDEALIS_EXAMPLE_BUG", "1")]);
    assert_eq!(r.code, Some(1), "{}{}", r.stdout, r.stderr);
    let rep = report(&r);
    assert_eq!(rep["status"], "mismatch");
    let m = &rep["mismatch"];
    assert_eq!(m["actual"]["value"], "2");
    assert_eq!(m["expected"][0]["value"], "3");
    assert_eq!(actions(&m["case"]).last().unwrap(), "inc");
}

#[test]
fn property_passes_a_correct_driver() {
    let r = drive(
        &[
            "--property",
            "--seed",
            "7",
            "--cases",
            "32",
            "--min-length",
            "4",
            "--max-length",
            "32",
        ],
        &[],
    );
    assert_eq!(r.code, Some(0), "{}{}", r.stdout, r.stderr);
    assert_eq!(report(&r)["status"], "passed");
}

#[test]
fn property_shrinks_below_the_generation_minimum() {
    let r = drive(
        &[
            "--property",
            "--seed",
            "1",
            "--cases",
            "64",
            "--min-length",
            "8",
            "--max-length",
            "48",
        ],
        &[("IDEALIS_EXAMPLE_BUG", "1")],
    );
    assert_eq!(r.code, Some(1), "{}{}", r.stdout, r.stderr);
    let rep = report(&r);
    assert_eq!(rep["status"], "failed");
    assert_eq!(rep["shrink"]["status"], "minimal");
    assert_eq!(actions(&rep["counterexample"]), ["inc", "inc", "inc"]);
    // The mismatch carries the counterexample itself, not a rebuilt case.
    assert_eq!(rep["mismatch"]["case"], rep["counterexample"]);
    assert_eq!(rep["mismatch"]["actual"]["value"], "2");
}

#[test]
fn replay_runs_a_saved_case_once() {
    let dir = std::env::temp_dir().join(format!("idealis-drive-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("rep.json");
    let r = drive(
        &[
            "--property",
            "--seed",
            "1",
            "--cases",
            "64",
            "--min-length",
            "8",
            "--max-length",
            "48",
            "--report",
            path.to_str().unwrap(),
        ],
        &[("IDEALIS_EXAMPLE_BUG", "1")],
    );
    assert_eq!(r.code, Some(1));
    let rep: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    let case_path = dir.join("case.json");
    std::fs::write(
        &case_path,
        serde_json::to_vec(&rep["counterexample"]).unwrap(),
    )
    .unwrap();
    let buggy = drive(
        &["--replay", case_path.to_str().unwrap()],
        &[("IDEALIS_EXAMPLE_BUG", "1")],
    );
    assert_eq!(buggy.code, Some(1), "{}{}", buggy.stdout, buggy.stderr);
    let fixed = drive(&["--replay", case_path.to_str().unwrap()], &[]);
    assert_eq!(fixed.code, Some(0), "{}{}", fixed.stdout, fixed.stderr);
}

#[test]
fn driver_failure_is_not_a_mismatch() {
    let r = drive(&[], &[("IDEALIS_DRIVER_FAIL", "step")]);
    assert_eq!(r.code, Some(2), "{}{}", r.stdout, r.stderr);
    assert!(
        r.stderr.contains("driver failure requested"),
        "{}",
        r.stderr
    );
}

#[test]
fn a_driver_that_exits_early_is_an_error() {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_idealis"));
    let out = cmd
        .args(["drive", "--model", MODEL, "--", "true"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
}
