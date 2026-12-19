//! `conform_observed` (#310): an implementation that keeps part of its
//! state private reports only the observed fields, state variables or
//! model-level `derive` names, and is compared with the model there.
use idealis_check::conform::{Driver, Status, conform, conform_observed};
use serde_json::{Value, json};

/// A wait that gives up after `giveUpAfter` quiet units. The
/// implementation keeps `elapsed` private and shows `shown`, which merges
/// Waiting and Seen into Open. Seen never gives up.
const WATCH: &str = r#"
enum Reading = Quiet | Signal
enum Phase = Waiting | Seen | GaveUp
enum Shown = Open | Closed

model Watch {
  rel giveUpAfter: one Nat
  var phase: one Phase
  var elapsed: one Nat
  init {
    INIT
    elapsed = 0
  }

  derive shown = if { phase = GaveUp } then Closed else Open

  behavior tick(r: Reading) {
    guard { phase in Waiting + Seen }
    update {
      elapsed = if { phase = Seen } then elapsed else elapsed + 1
      phase = if { phase = Seen or r = Signal } then Seen
        else if { elapsed + 1 >= giveUpAfter } then GaveUp
        else phase
    }
  }

  config real { giveUpAfter = 3, scope Int = 0..4 }
}
"#;

fn model(init: &str) -> idealis_model::Model {
    // Tests run in parallel: each load writes its own file.
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let path = std::env::temp_dir().join(format!(
        "idealis-conform-observed-{}-{}.ideal",
        std::process::id(),
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    std::fs::write(&path, WATCH.replace("INIT", init)).unwrap();
    let (model, _) =
        idealis_check::project::load_configurable_model_source(path.to_str().unwrap()).unwrap();
    model.into_model().configured("real").unwrap()
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Phase {
    Waiting,
    Seen,
    GaveUp,
}

/// The implementation. `LATE` gives up one unit late; `start` is the phase
/// a fresh instance begins in.
struct Watch<const LATE: bool> {
    start: Phase,
    give_up_after: u64,
    phase: Phase,
    elapsed: u64,
    /// The fields `observe` reports, in the order given.
    fields: &'static [&'static str],
    /// Report `shown` as a one-element array instead of a scalar.
    shown_as_set: bool,
}

impl<const LATE: bool> Watch<LATE> {
    fn new(fields: &'static [&'static str]) -> Self {
        Self {
            start: Phase::Waiting,
            give_up_after: 0,
            phase: Phase::Waiting,
            elapsed: 0,
            fields,
            shown_as_set: false,
        }
    }

    fn observe(&self) -> Value {
        let shown = if self.phase == Phase::GaveUp {
            "Closed"
        } else {
            "Open"
        };
        let mut object = serde_json::Map::new();
        for field in self.fields {
            let value = match *field {
                "shown" if self.shown_as_set => json!([shown]),
                "shown" => json!(shown),
                "elapsed" => json!(self.elapsed),
                "phase" => json!(format!("{:?}", self.phase)),
                other => panic!("{other}"),
            };
            object.insert((*field).into(), value);
        }
        Value::Object(object)
    }
}

impl<const LATE: bool> Driver for Watch<LATE> {
    fn reset(&mut self, config: &Value) -> Result<Value, String> {
        self.give_up_after = config["giveUpAfter"].as_u64().ok_or("no giveUpAfter")?;
        self.phase = self.start;
        self.elapsed = 0;
        Ok(self.observe())
    }

    fn apply(&mut self, command: &Value) -> Result<(bool, Value), String> {
        let signal = command["r"] == "Signal";
        if self.phase == Phase::GaveUp {
            return Ok((false, self.observe()));
        }
        if self.phase == Phase::Waiting {
            self.elapsed += 1;
            let limit = if LATE {
                self.give_up_after + 1
            } else {
                self.give_up_after
            };
            if signal {
                self.phase = Phase::Seen;
            } else if self.elapsed >= limit {
                self.phase = Phase::GaveUp;
            }
        }
        Ok((true, self.observe()))
    }
}

#[test]
fn an_implementation_that_hides_a_variable_matches_on_what_it_shows() {
    let model = model("phase = Waiting");
    let report = conform_observed(
        &model,
        &mut Watch::<false>::new(&["shown"]),
        Default::default(),
        &["shown".into()],
    );
    assert_eq!(report.status, Status::Matched, "{report:?}");
    assert!(report.transitions > 0, "{report:?}");
    // The whole-state comparison needs the private variables.
    let report = conform(
        &model,
        &mut Watch::<false>::new(&["shown"]),
        Default::default(),
    );
    assert_eq!(report.status, Status::Invalid, "{report:?}");
}

#[test]
fn a_late_give_up_is_a_mismatch_at_the_observed_field() {
    let report = conform_observed(
        &model("phase = Waiting"),
        &mut Watch::<true>::new(&["shown"]),
        Default::default(),
        &["shown".into()],
    );
    assert_eq!(report.status, Status::Mismatch, "{report:?}");
    let failure = report.failure.unwrap();
    assert_eq!(
        failure.expected,
        json!({"shown": ["Closed"]}),
        "{failure:?}"
    );
    assert_eq!(failure.actual, json!({"shown": "Open"}), "{failure:?}");
    assert_eq!(failure.path.len(), 3, "{failure:?}");
}

#[test]
fn a_derive_may_be_reported_as_a_set() {
    let mut driver = Watch::<false>::new(&["shown"]);
    driver.shown_as_set = true;
    let report = conform_observed(
        &model("phase = Waiting"),
        &mut driver,
        Default::default(),
        &["shown".into()],
    );
    assert_eq!(report.status, Status::Matched, "{report:?}");
}

#[test]
fn an_observed_variable_is_checked_against_the_schema() {
    let model = model("phase = Waiting");
    let report = conform_observed(
        &model,
        &mut Watch::<false>::new(&["elapsed", "shown"]),
        Default::default(),
        &["elapsed".into(), "shown".into()],
    );
    assert_eq!(report.status, Status::Matched, "{report:?}");
    // Reporting a field that is not observed fails the schema of the
    // observation.
    let report = conform_observed(
        &model,
        &mut Watch::<false>::new(&["elapsed", "shown"]),
        Default::default(),
        &["shown".into()],
    );
    assert_eq!(report.status, Status::Invalid, "{report:?}");
}

#[test]
fn every_model_state_that_fits_the_observations_is_kept() {
    // Waiting and Seen both show Open at the start. An implementation that
    // starts in Seen never gives up, as the model's Seen does; it is not
    // compared with the Waiting branch alone.
    let mut driver = Watch::<false>::new(&["shown"]);
    driver.start = Phase::Seen;
    let report = conform_observed(
        &model("phase in Waiting + Seen"),
        &mut driver,
        Default::default(),
        &["shown".into()],
    );
    assert_eq!(report.status, Status::Matched, "{report:?}");
    // Shown alone cannot tell the starts apart, but `phase` can: an
    // implementation that starts in GaveUp is not an initial state.
    let mut driver = Watch::<false>::new(&["shown"]);
    driver.start = Phase::GaveUp;
    let report = conform_observed(
        &model("phase in Waiting + Seen"),
        &mut driver,
        Default::default(),
        &["shown".into()],
    );
    assert_eq!(report.status, Status::Mismatch, "{report:?}");
}

#[test]
fn an_unknown_or_repeated_field_is_an_error() {
    let model = model("phase = Waiting");
    for observe in [vec!["nothing"], vec!["shown", "shown"], vec![]] {
        let observe: Vec<String> = observe.into_iter().map(Into::into).collect();
        let report = conform_observed(
            &model,
            &mut Watch::<false>::new(&["shown"]),
            Default::default(),
            &observe,
        );
        assert_eq!(report.status, Status::Error, "{observe:?}: {report:?}");
        assert_eq!(report.calls, 0, "{observe:?}: {report:?}");
    }
}

/// Reports one fixed value for every state.
struct Fixed(Value);

impl Driver for Fixed {
    fn reset(&mut self, _: &Value) -> Result<Value, String> {
        Ok(self.0.clone())
    }
    fn apply(&mut self, _: &Value) -> Result<(bool, Value), String> {
        Ok((true, self.0.clone()))
    }
}

#[test]
fn a_derived_pair_keeps_the_order_of_its_components() {
    let model = idealis_model::parse(
        "enum T = A | Z
model Pairs {
  var x: one T
  init { x = Z }
  derive pair = x -> A
  behavior stay() {}
}",
    )
    .unwrap();
    let run = |pair: Value| {
        conform_observed(
            &model,
            &mut Fixed(json!({ "pair": pair })),
            Default::default(),
            &["pair".into()],
        )
        .status
    };
    assert_eq!(run(json!([["Z", "A"]])), Status::Matched);
    assert_eq!(run(json!([["A", "Z"]])), Status::Mismatch);
}
