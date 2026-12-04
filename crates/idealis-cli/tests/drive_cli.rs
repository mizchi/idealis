use std::process::Command;

const MODEL: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/specs/stdio-driver/counter.json"
);
const DRIVER: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/drivers/counter.pl");
const COIN_MODEL: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/specs/stdio-driver/coin.json"
);
const COIN_DRIVER: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/drivers/coin.pl");
const CAP_MODEL: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/specs/stdio-driver/frequency-cap.json"
);
const CAP_DRIVER: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/drivers/frequency_cap.pl"
);
// The same graphs in the compact v2 encoding (stringifyFiniteModel).
const COMPACT_MODEL: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/specs/stdio-driver/counter.compact.json"
);
const COMPACT_COIN_MODEL: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/specs/stdio-driver/coin.compact.json"
);
const IDLE_MODEL: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/specs/stdio-driver/idle.json"
);

struct Run {
    code: Option<i32>,
    stdout: String,
    stderr: String,
}

fn drive(args: &[&str], env: &[(&str, &str)]) -> Run {
    drive_with(MODEL, DRIVER, args, env)
}

fn drive_with(model: &str, driver: &str, args: &[&str], env: &[(&str, &str)]) -> Run {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_idealis"));
    cmd.arg("drive")
        .arg("--model")
        .arg(model)
        .args(args)
        .args(["--", "perl", driver]);
    cmd.env_remove("IDEALIS_EXAMPLE_BUG")
        .env_remove("IDEALIS_EXAMPLE_RACE")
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

fn temp_dir(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("idealis-drive-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn assert_host_error(r: &Run, needle: &str) {
    assert_eq!(r.code, Some(2), "{}{}", r.stdout, r.stderr);
    assert!(
        r.stdout.is_empty(),
        "no report on a host error: {}",
        r.stdout
    );
    assert!(r.stderr.contains(needle), "{}", r.stderr);
}

#[test]
fn a_hello_with_another_version_is_an_error() {
    assert_host_error(
        &drive(&[], &[("IDEALIS_DRIVER_FAIL", "hello-version")]),
        "version 1",
    );
}

#[test]
fn a_reply_that_is_not_json_is_an_error() {
    assert_host_error(
        &drive(&[], &[("IDEALIS_DRIVER_FAIL", "not-json")]),
        "not JSON",
    );
}

#[test]
fn a_step_reply_without_an_observation_is_an_error() {
    assert_host_error(
        &drive(&[], &[("IDEALIS_DRIVER_FAIL", "no-observation")]),
        "no observation",
    );
}

#[test]
fn replaying_a_case_the_model_cannot_run_is_an_error() {
    let dir = temp_dir("invalid-replay");
    let path = dir.join("case.json");
    std::fs::write(
        &path,
        serde_json::to_vec(&serde_json::json!({
            "format": "idealis.test-case", "version": 1, "rng": "xorshift32-v1",
            "generatorId": "bounded-counter", "generatorVersion": "1", "seed": 1, "index": 0,
            "actions": [{"type": "string", "value": "dec"}],
        }))
        .unwrap(),
    )
    .unwrap();
    let r = drive(&["--replay", path.to_str().unwrap()], &[]);
    assert_host_error(&r, "cannot run");
}

#[test]
fn edge_cover_reports_edges_a_correct_nondeterministic_sut_does_not_reach() {
    let r = drive_with(COIN_MODEL, COIN_DRIVER, &[], &[]);
    assert_eq!(r.code, Some(0), "{}{}", r.stdout, r.stderr);
    let rep = report(&r);
    assert_eq!(rep["status"], "matched");
    assert_eq!(rep["transitions"], 5);
    assert_eq!(rep["cases"], 4, "one path per reachable transition");
    let unreached = rep["unreached"].as_array().unwrap();
    assert_eq!(unreached.len(), 1, "{rep}");
    assert_eq!(unreached[0]["source"], "t");
    assert_eq!(unreached[0]["action"]["value"], "take-t");
    let unreachable = rep["unreachable"].as_array().unwrap();
    assert_eq!(unreachable.len(), 1, "{rep}");
    assert_eq!(unreachable[0]["source"], "orphan");
}

#[test]
fn the_check_stops_at_the_first_mismatch() {
    // The driver refuses every step after the bug fired, so running past the mismatch would fail.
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
        &[
            ("IDEALIS_EXAMPLE_BUG", "1"),
            ("IDEALIS_DRIVER_FAIL", "after-bug"),
        ],
    );
    assert_eq!(r.code, Some(1), "{}{}", r.stdout, r.stderr);
    let rep = report(&r);
    assert_eq!(actions(&rep["counterexample"]), ["inc", "inc", "inc"]);
    assert_eq!(rep["mismatch"]["case"], rep["counterexample"]);
    assert_eq!(rep["mismatch"]["checkedSteps"], 3);
}

#[test]
fn a_driver_that_stops_replying_times_out() {
    let start = std::time::Instant::now();
    let r = drive(&["--timeout", "300"], &[("IDEALIS_DRIVER_FAIL", "hang")]);
    assert_host_error(&r, "300 ms");
    assert!(
        start.elapsed() < std::time::Duration::from_secs(10),
        "{:?}",
        start.elapsed()
    );
}

#[test]
fn numeric_options_reject_values_past_their_width() {
    let r = drive(&["--seed", "4294967297"], &[]);
    assert_host_error(&r, "--seed is too large");
    let r = drive(&["--timeout", "0"], &[]);
    assert_host_error(&r, "--timeout");
}

#[test]
fn a_failed_bye_is_an_error() {
    assert_host_error(
        &drive(&[], &[("IDEALIS_DRIVER_FAIL", "bye")]),
        "bye failure requested",
    );
}

#[test]
fn a_driver_exiting_nonzero_is_an_error() {
    assert_host_error(
        &drive(&[], &[("IDEALIS_DRIVER_FAIL", "exit")]),
        "driver exited with",
    );
}

#[test]
fn a_model_without_transitions_still_checks_the_reset() {
    let r = drive_with(IDLE_MODEL, DRIVER, &[], &[]);
    assert_eq!(r.code, Some(0), "{}{}", r.stdout, r.stderr);
    let rep = report(&r);
    assert_eq!(rep["cases"], 1);
    assert_eq!(rep["transitions"], 0);
}

fn concurrent(args: &[&str], env: &[(&str, &str)]) -> Run {
    let mut all = vec!["--concurrent"];
    all.extend_from_slice(args);
    drive_with(CAP_MODEL, CAP_DRIVER, &all, env)
}

#[test]
fn concurrent_passes_a_linearizable_driver() {
    let r = concurrent(&["--processes", "3", "--length", "4", "--cases", "32"], &[]);
    assert_eq!(r.code, Some(0), "{}{}", r.stdout, r.stderr);
    let rep = report(&r);
    assert_eq!(rep["mode"], "concurrent");
    assert_eq!(rep["status"], "linearizable");
    assert_eq!(rep["cases"], 32);
    assert_eq!(rep["processes"], 3);
    assert!(rep.get("counterexample").is_none());
}

#[test]
fn concurrent_reports_a_lost_update_as_not_linearizable() {
    let dir = temp_dir("concurrent-race");
    let out = dir.join("report.json");
    let r = concurrent(
        &["--processes", "3", "--report", out.to_str().unwrap()],
        &[("IDEALIS_EXAMPLE_RACE", "1")],
    );
    assert_eq!(r.code, Some(1), "{}{}", r.stdout, r.stderr);
    let rep = report(&r);
    assert_eq!(rep["status"], "not-linearizable");
    let saved: serde_json::Value = serde_json::from_slice(&std::fs::read(&out).unwrap()).unwrap();
    assert_eq!(saved, rep);
    let cx = &rep["counterexample"];
    assert_eq!(cx["processes"].as_array().unwrap().len(), 3);
    let h = &cx["history"];
    assert_eq!(h["format"], "modelt.concurrent-history");
    assert_eq!(h["model"], "frequency-cap");
    assert_eq!(h["initial"]["value"], "0");
    let events = h["events"].as_array().unwrap();
    let ops: usize = cx["processes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p.as_array().unwrap().len())
        .sum();
    assert_eq!(
        events.len(),
        2 * ops,
        "one invoke and one return per action"
    );
    // Real-time order: the driver listed the events backwards, the host sorted them.
    assert_eq!(events[0]["kind"], "invoke");
    assert_eq!(events[events.len() - 1]["kind"], "return");
}

#[test]
fn concurrent_runs_are_reproducible_from_the_seed() {
    let env = [("IDEALIS_EXAMPLE_RACE", "1")];
    let a = report(&concurrent(&["--seed", "7"], &env));
    let b = report(&concurrent(&["--seed", "7"], &env));
    assert_eq!(a, b);
}

#[test]
fn concurrent_needs_every_action_enabled_everywhere() {
    // The bounded counter cannot dec at 0 or inc at 3.
    assert_host_error(
        &drive(&["--concurrent"], &[]),
        "enabled in every reachable state",
    );
}

#[test]
fn concurrent_reports_an_exhausted_node_budget_as_inconclusive() {
    let r = concurrent(
        &["--processes", "4", "--length", "4", "--max-nodes", "1"],
        &[],
    );
    assert_eq!(r.code, Some(2), "{}{}", r.stdout, r.stderr);
    assert_eq!(report(&r)["status"], "inconclusive");
}

#[test]
fn concurrent_driver_faults_are_errors() {
    for (fault, needle) in [
        ("run", "run failure requested"),
        ("run-no-return", "miss the invoke or return"),
        ("run-early", "returns before it is invoked"),
        ("run-bad-obs", "not a portable value"),
    ] {
        assert_host_error(&concurrent(&[], &[("IDEALIS_DRIVER_FAIL", fault)]), needle);
    }
    // A sequential-only driver answers the unknown op with ok:false.
    let r = drive_with(CAP_MODEL, DRIVER, &["--concurrent"], &[]);
    assert_host_error(&r, "unknown op run");
}

#[test]
fn concurrent_options_are_checked() {
    assert_host_error(&concurrent(&["--processes", "0"], &[]), "--processes");
    assert_host_error(&concurrent(&["--processes", "65"], &[]), "--processes");
    assert_host_error(&concurrent(&["--length", "0"], &[]), "--length");
    assert_host_error(&concurrent(&["--max-nodes", "0"], &[]), "--max-nodes");
}

/// Writes an unbounded-counter chain of `states` states with `reads` no-op actions per state.
/// The counter driver matches it, so only the configured limits decide whether it runs.
fn chain_model(name: &str, states: usize, reads: usize) -> String {
    let int = |n: usize| serde_json::json!({"type": "int", "value": n.to_string()});
    let action = |a: String| serde_json::json!({"type": "string", "value": a});
    let states: Vec<_> = (0..states)
        .map(|i| {
            let mut transitions = vec![];
            if i + 1 < states {
                transitions.push(serde_json::json!({"action": action("inc".into()), "target": (i + 1).to_string(), "observation": int(i + 1)}));
            }
            if i > 0 {
                transitions.push(serde_json::json!({"action": action("dec".into()), "target": (i - 1).to_string(), "observation": int(i - 1)}));
            }
            for r in 0..reads {
                transitions.push(serde_json::json!({"action": action(format!("read{r}")), "target": i.to_string(), "observation": int(i)}));
            }
            serde_json::json!({"key": i.to_string(), "violations": [], "transitions": transitions})
        })
        .collect();
    let model = serde_json::json!({
        "format": "modelt.finite-model", "version": 1, "name": "bounded-counter",
        "initial": [{"key": "0", "observation": int(0)}], "states": states,
    });
    let path = temp_dir(name).join("model.json");
    std::fs::write(&path, serde_json::to_vec(&model).unwrap()).unwrap();
    path.to_string_lossy().into_owned()
}

/// A limit error names the limit, its configured value and the flag that raises it.
fn assert_limit_error(r: &Run, name: &str, configured: &str, flag: &str) {
    assert_host_error(r, &format!("limits.{name} = {configured}"));
    assert!(r.stderr.contains(flag), "{}", r.stderr);
}

#[test]
fn property_case_length_limit_is_named_and_can_be_raised() {
    let long = [
        "--property",
        "--cases",
        "4",
        "--min-length",
        "150",
        "--max-length",
        "200",
    ];
    assert_limit_error(&drive(&long, &[]), "maxActions", "128", "--max-actions");
    let r = drive(&[&long[..], &["--max-actions", "200"]].concat(), &[]);
    assert_eq!(r.code, Some(0), "{}{}", r.stdout, r.stderr);
    assert_eq!(report(&r)["status"], "passed");
}

#[test]
fn property_case_count_limit_is_named_and_can_be_raised() {
    let many = ["--property", "--cases", "300", "--max-length", "4"];
    assert_limit_error(&drive(&many, &[]), "maxCases", "256", "--max-cases");
    let r = drive(&[&many[..], &["--max-cases", "300"]].concat(), &[]);
    assert_eq!(r.code, Some(0), "{}{}", r.stdout, r.stderr);
    assert_eq!(report(&r)["cases"], 300);
}

#[test]
fn property_generator_state_limit_is_named_and_can_be_raised() {
    let model = chain_model("states", 1100, 0);
    let args = ["--property", "--cases", "4", "--max-length", "8"];
    let r = drive_with(&model, DRIVER, &args, &[]);
    assert_limit_error(&r, "maxStates", "1024", "--max-states");
    let r = drive_with(
        &model,
        DRIVER,
        &[&args[..], &["--max-states", "1100"]].concat(),
        &[],
    );
    assert_eq!(r.code, Some(0), "{}{}", r.stdout, r.stderr);
}

#[test]
fn property_generator_transition_limit_is_named_and_can_be_raised() {
    let model = chain_model("transitions", 1000, 10);
    let args = ["--property", "--cases", "4", "--max-length", "8"];
    let r = drive_with(&model, DRIVER, &args, &[]);
    assert_limit_error(&r, "maxTransitions", "10000", "--max-transitions");
    let r = drive_with(
        &model,
        DRIVER,
        &[&args[..], &["--max-transitions", "20000"]].concat(),
        &[],
    );
    assert_eq!(r.code, Some(0), "{}{}", r.stdout, r.stderr);
}

#[test]
fn limit_options_reject_zero_and_values_past_the_ceiling() {
    for flag in [
        "--max-actions",
        "--max-cases",
        "--max-states",
        "--max-transitions",
        "--max-trial-bytes",
    ] {
        assert_host_error(&drive(&["--property", flag, "0"], &[]), flag);
        assert_host_error(&drive(&["--property", flag, "4294967295"], &[]), "ceiling");
    }
}

#[test]
fn compact_models_drive_exactly_like_expanded_ones() {
    let property = [
        "--property",
        "--seed",
        "11",
        "--cases",
        "16",
        "--max-length",
        "12",
    ];
    for (expanded, compact, driver) in [
        (MODEL, COMPACT_MODEL, DRIVER),
        (COIN_MODEL, COMPACT_COIN_MODEL, COIN_DRIVER),
    ] {
        for (args, env) in [
            (&[][..], &[][..]),
            (&[][..], &[("IDEALIS_EXAMPLE_BUG", "1")][..]),
            (&property[..], &[][..]),
            (&property[..], &[("IDEALIS_EXAMPLE_BUG", "1")][..]),
        ] {
            let left = drive_with(expanded, driver, args, env);
            let right = drive_with(compact, driver, args, env);
            assert_eq!(left.code, right.code, "{}{}", right.stdout, right.stderr);
            assert_eq!(report(&left), report(&right), "{args:?} {env:?}");
        }
    }
}
