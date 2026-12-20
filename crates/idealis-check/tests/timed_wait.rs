//! A timed state machine split into components and checked against an
//! implementation (issue #317): the fixtures of `fixtures/composition/
//! timed-wait` answer as their comments say under every checker that
//! supports them, and `conform` compares the standalone root of the wait
//! with an implementation that keeps real time in milliseconds.
use idealis_check::conform::{Driver, Status, conform};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::Command;

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/composition/timed-wait")
        .join(name)
}

/// `(config, question, verdict, depth)`.
type Row = (String, String, String, Option<u64>);

/// The exit code and the row of each question of a plain run under every
/// checker: the reference evaluator, explicit and rprob answer it with the
/// same verdict and depth, completely. SAT lowers the integers (#322) and
/// searches a bounded number of steps: a path it finds is the same, and a
/// deeper one it may miss.
fn answers(path: &Path) -> (Option<i32>, Vec<Row>) {
    let output = Command::new(env!("CARGO_BIN_EXE_idealis-check"))
        .arg(path)
        .args(["--checker", "all"])
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    let report: Value = serde_json::from_str(&stdout).unwrap_or_else(|_| panic!("{output:?}"));
    let mut found = Vec::new();
    for entry in report.as_array().unwrap() {
        assert_eq!(entry["disagreement"], false, "{entry}");
        let all = entry["answers"].as_array().unwrap();
        let checkers: Vec<_> = all
            .iter()
            .map(|answer| answer["checker"].as_str().unwrap())
            .collect();
        assert_eq!(
            checkers,
            ["reference", "explicit", "sat", "rprob"],
            "{entry}"
        );
        let (sat, answers): (Vec<_>, Vec<_>) = all.iter().partition(|a| a["checker"] == "sat");
        let answer = answers[0];
        for other in answers {
            assert_eq!(other["coverage"]["kind"], "complete", "{entry}");
            assert_eq!(other["verdict"], answer["verdict"], "{entry}");
            assert_eq!(other["depth"], answer["depth"], "{entry}");
        }
        assert_eq!(sat[0]["coverage"]["kind"], "bounded", "{entry}");
        if sat[0]["depth"].is_u64() {
            assert_eq!(sat[0]["verdict"], answer["verdict"], "{entry}");
            assert_eq!(sat[0]["depth"], answer["depth"], "{entry}");
        } else {
            let missed = matches!(answer["verdict"].as_str(), Some("reachable" | "violated"));
            let none = if missed {
                "unreachable or holds"
            } else {
                "the same"
            };
            assert!(
                sat[0]["verdict"] == answer["verdict"]
                    || (missed
                        && matches!(sat[0]["verdict"].as_str(), Some("unreachable" | "holds"))),
                "SAT answers {none}: {entry}"
            );
        }
        found.push((
            entry["config"].as_str().unwrap().to_owned(),
            entry["question"].as_str().unwrap().to_owned(),
            answer["verdict"].as_str().unwrap().to_owned(),
            answer["depth"].as_u64(),
        ));
    }
    (output.status.code(), found)
}

fn row(config: &str, question: &str, verdict: &str, depth: Option<u64>) -> Row {
    (config.into(), question.into(), verdict.into(), depth)
}

#[test]
fn each_change_of_order_has_its_own_config() {
    assert_eq!(
        answers(&fixture("wait.ideal")),
        (
            Some(0),
            vec![
                row("real", "w_GivesUpOnlyAfterRetrying", "holds", None),
                row("real", "w_GivesUp", "reachable", Some(4)),
                row("real", "Declarations", "holds", None),
                row(
                    "giveUpFirst",
                    "w_GivesUpOnlyAfterRetrying",
                    "violated",
                    Some(2)
                ),
                row("giveUpFirst", "w_GivesUp", "reachable", Some(2)),
                row("giveUpFirst", "Declarations", "holds", None),
            ]
        )
    );
}

/// A copy of wait.ideal with one text replaced and one config added.
fn wait_variant(name: &str, from: &str, to: &str) -> PathBuf {
    let text = std::fs::read_to_string(fixture("wait.ideal")).unwrap();
    assert!(text.contains(from), "{from}");
    let text = text.replace(from, to).replace(
        "config real {",
        "config capBelowGiveUp { retryAfter = 2, giveUpAfter = 4, cap = 3, scope Int = 0..6 }\n  config real {",
    );
    let path = std::env::temp_dir().join(format!(
        "idealis-timed-wait-{}-{name}.ideal",
        std::process::id()
    ));
    std::fs::write(&path, text).unwrap();
    path
}

#[test]
fn the_fact_keeps_saturation_from_hiding_a_comparison() {
    // A cap below the give-up wait stops the elapsed time before it: the
    // wait never gives up, and nothing else says so.
    let fact = "  fact { retryAfter < cap, giveUpAfter < cap }\n";
    let (_, without) = answers(&wait_variant("without-fact", fact, ""));
    assert!(
        without.contains(&row("capBelowGiveUp", "w_GivesUp", "unreachable", None)),
        "{without:?}"
    );
    // With the fact, that config has no initial state, and a plain run
    // fails on it.
    let (code, with) = answers(&wait_variant("with-fact", fact, fact));
    assert_eq!(code, Some(1));
    for question in ["w_GivesUpOnlyAfterRetrying", "w_GivesUp", "Declarations"] {
        assert!(
            with.contains(&row("capBelowGiveUp", question, "empty", None)),
            "{with:?}"
        );
    }
}

#[test]
fn a_bound_on_lost_readings_shows_where_the_property_breaks() {
    assert_eq!(
        answers(&fixture("watch.ideal")),
        (
            Some(0),
            vec![
                row("fewLosses", "GivesUpOnlyWithoutSignal", "holds", None),
                row("fewLosses", "w_GivesUpOnlyAfterRetrying", "holds", None),
                row("fewLosses", "w_GivesUp", "reachable", Some(5)),
                row("fewLosses", "Declarations", "holds", None),
                row(
                    "manyLosses",
                    "GivesUpOnlyWithoutSignal",
                    "violated",
                    Some(4)
                ),
                row("manyLosses", "w_GivesUpOnlyAfterRetrying", "holds", None),
                row("manyLosses", "w_GivesUp", "reachable", Some(4)),
                row("manyLosses", "Declarations", "holds", None),
            ]
        )
    );
}

#[test]
fn a_saturated_count_drops_a_request_unless_it_alternates() {
    assert_eq!(
        answers(&fixture("handshake.ideal")),
        (
            Some(0),
            vec![
                row("saturating", "OwedIsPending", "violated", Some(7)),
                row("saturating", "Declarations", "holds", None),
                row("alternating", "OwedIsPending", "holds", None),
                row("alternating", "Declarations", "holds", None),
            ]
        )
    );
    // A request that changes the count while one is pending: two changes
    // bring an alternating count back to the one taken, and the request is
    // dropped as well.
    let text = std::fs::read_to_string(fixture("handshake.ideal")).unwrap();
    let joins = "sent = if { pending } then sent else next(sent)";
    assert!(text.contains(joins));
    let path = std::env::temp_dir().join(format!(
        "idealis-timed-wait-{}-no-join.ideal",
        std::process::id()
    ));
    std::fs::write(&path, text.replace(joins, "sent = next(sent)")).unwrap();
    let (_, found) = answers(&path);
    assert!(
        found.contains(&row("alternating", "OwedIsPending", "violated", Some(5))),
        "{found:?}"
    );
}

/// One model time unit is one minute of the implementation.
const UNIT_MS: u64 = 60_000;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Phase {
    Waiting,
    Retrying,
    Seen,
    GaveUp,
}

/// A sans-IO wait: it reads the time it is given and keeps its waits in
/// milliseconds. With `LATE`, it gives up one unit late (`>` for `>=`).
struct Wait<const LATE: bool> {
    retry_after_ms: u64,
    give_up_after_ms: u64,
    started_ms: u64,
    last_ms: u64,
    phase: Phase,
    retried: bool,
}

impl<const LATE: bool> Wait<LATE> {
    fn new(now_ms: u64, retry_after_ms: u64, give_up_after_ms: u64) -> Self {
        Self {
            retry_after_ms,
            give_up_after_ms,
            started_ms: now_ms,
            last_ms: now_ms,
            phase: Phase::Waiting,
            retried: false,
        }
    }

    /// The reading of the time unit ending at `now_ms`; false once the wait
    /// is over.
    fn on_reading(&mut self, now_ms: u64, signal: bool) -> bool {
        if matches!(self.phase, Phase::Seen | Phase::GaveUp) {
            return false;
        }
        self.last_ms = now_ms;
        let waited = now_ms - self.started_ms;
        let give_up = if LATE {
            waited > self.give_up_after_ms
        } else {
            waited >= self.give_up_after_ms
        };
        if signal {
            self.phase = Phase::Seen;
        } else if give_up {
            self.phase = Phase::GaveUp;
        } else if waited >= self.retry_after_ms {
            self.phase = Phase::Retrying;
            self.retried = true;
        }
        true
    }

    /// The time between the start and the last reading.
    fn waited_ms(&self) -> u64 {
        self.last_ms - self.started_ms
    }
}

/// The driver keeps the clock: each `w_tick` is one unit later. It reads
/// the waited time right after the call that set it, and maps it to model
/// units saturated at the config's cap, as `sat` does.
struct Clocked<const LATE: bool> {
    now_ms: u64,
    cap: u64,
    wait: Option<Wait<LATE>>,
}

impl<const LATE: bool> Clocked<LATE> {
    fn state(&self) -> Value {
        let wait = self.wait.as_ref().unwrap();
        json!({
            "w_phase": format!("{:?}", wait.phase),
            "w_elapsed": (wait.waited_ms() / UNIT_MS).min(self.cap),
            "w_retried": wait.retried,
        })
    }
}

impl<const LATE: bool> Driver for Clocked<LATE> {
    fn reset(&mut self, config: &Value) -> Result<Value, String> {
        let units = |name: &str| config[name].as_u64().ok_or(format!("no {name}"));
        self.now_ms = 1_000_000;
        self.cap = units("cap")?;
        self.wait = Some(Wait::new(
            self.now_ms,
            units("retryAfter")? * UNIT_MS,
            units("giveUpAfter")? * UNIT_MS,
        ));
        Ok(self.state())
    }

    fn apply(&mut self, command: &Value) -> Result<(bool, Value), String> {
        let signal = match (&command["kind"], command["r"].as_str()) {
            (kind, Some(reading)) if kind == "w_tick" => reading == "Signal",
            _ => return Err(format!("unknown command {command}")),
        };
        let later = self.now_ms + UNIT_MS;
        let accepted = self.wait.as_mut().unwrap().on_reading(later, signal);
        if accepted {
            self.now_ms = later;
        }
        Ok((accepted, self.state()))
    }
}

/// The root model of wait.ideal, loaded as the command line loads a file
/// with a component before its root, in one config.
fn wait_alone(config: &str) -> idealis_model::Model {
    let path = fixture("wait.ideal");
    let (model, _) =
        idealis_check::project::load_configurable_model_source(path.to_str().unwrap()).unwrap();
    model.into_model().configured(config).unwrap()
}

#[test]
fn conform_compares_the_component_state_with_an_implementation_in_milliseconds() {
    for config in ["real", "giveUpFirst"] {
        let model = wait_alone(config);
        let mut driver = Clocked::<false> {
            now_ms: 0,
            cap: 0,
            wait: None,
        };
        let report = conform(&model, &mut driver, Default::default());
        assert_eq!(report.status, Status::Matched, "{config}: {report:?}");
        assert!(report.transitions > 0, "{config}: {report:?}");
    }
    // Giving up one unit late is a mismatch at the tick where the model
    // gives up.
    let mut late = Clocked::<true> {
        now_ms: 0,
        cap: 0,
        wait: None,
    };
    let report = conform(&wait_alone("real"), &mut late, Default::default());
    assert_eq!(report.status, Status::Mismatch, "{report:?}");
    let failure = report.failure.unwrap();
    assert_eq!(failure.expected["w_phase"], "GaveUp", "{failure:?}");
    assert_eq!(failure.actual["w_phase"], "Retrying", "{failure:?}");
}
