// A SAT `violated` or `reachable` answer carries the depth of the Alloy
// instance's first state that breaks or meets the property, counted in
// transitions, and the path to it decoded into the model's behaviors
// (issue #300). The path replays through the external checker verifier.
use idealis_check::{Answer, Budget, Coverage, Selection, Trace, Verdict};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

fn growing(steps: usize, checks: &str) -> idealis_model::Model {
    let source = format!(
        "model C {{\n\
         entity W\n\
         var done: set W\n\
         init {{ no done }}\n\
         behavior go(w: W) {{ guard {{ w not in done }} update {{ done = done + w }} }}\n\
         {checks}\n\
         scope W = 4, steps = {steps}\n}}\n"
    );
    idealis_model::parse(&source).unwrap_or_else(|error| panic!("{error}\n{source}"))
}

fn ask(model: &idealis_model::Model, question: &str, checker: &str) -> Answer {
    let report = idealis_check::check(
        model,
        question,
        &Selection::Named(checker.into()),
        Budget::default(),
    )
    .unwrap_or_else(|error| panic!("{checker} {question}: {error}"));
    report.answers.into_iter().next().unwrap()
}

/// The answer's path, through `checker-verify`'s verifier: its report.
fn replay(model: &idealis_model::Model, question: &str, answer: &Answer) -> Result<Value, String> {
    let witness = match &answer.trace {
        Some(Trace::Path(witness)) => witness.clone(),
        other => return Err(format!("no path: {other:?}")),
    };
    let request = idealis_check::conform::external::request(model, question, Budget::default())?;
    let id = serde_json::to_value(&request).unwrap()["requestId"].clone();
    let coverage = serde_json::to_value(answer.coverage).unwrap();
    let reply = serde_json::from_value(json!({
        "version": 1, "requestId": id, "verdict": answer.verdict,
        "coverage": coverage, "witness": witness,
    }))
    .map_err(|error| error.to_string())?;
    idealis_check::conform::external::verify(request, reply)
}

/// SAT's witness for `question`: same verdict as the reference evaluator,
/// a depth within the bound and not below the reference's shortest one,
/// and a path of that many behaviors that the verifier replays.
fn sat_witness(model: &idealis_model::Model, question: &str) -> (Answer, Answer) {
    let sat = ask(model, question, "sat");
    let reference = ask(model, question, "reference");
    assert_eq!(sat.verdict, reference.verdict, "{question}: {sat:?}");
    let Coverage::Bounded { steps } = sat.coverage else {
        panic!("{question}: {sat:?}");
    };
    let depth = sat.depth.unwrap_or_else(|| panic!("{question}: {sat:?}"));
    assert!(depth <= steps, "{question}: {sat:?}");
    assert!(reference.depth.is_some_and(|shortest| shortest <= depth));
    let report =
        replay(model, question, &sat).unwrap_or_else(|error| panic!("{question}: {error}"));
    assert_eq!(report["status"], "verified", "{question}: {report}");
    assert_eq!(report["depth"], json!(depth), "{question}: {report}");
    (sat, reference)
}

#[test]
fn a_sat_witness_at_depth_k_has_k_behaviors_that_replay() {
    for k in 1..=3 {
        let model = growing(
            k,
            &format!(
                "invariant Below {{ #done < {k} }}\n\
                 reachable Filled {{ #done = {k} }}\n\
                 transition Grows {{ #after(done) < {k} }}"
            ),
        );
        for question in ["Below", "Filled", "Grows"] {
            let (sat, reference) = sat_witness(&model, question);
            assert_eq!(sat.depth, Some(k), "{question} k = {k}: {sat:?}");
            assert_eq!(sat.depth, reference.depth, "{question} k = {k}");
            let Some(Trace::Path(path)) = &sat.trace else {
                unreachable!()
            };
            let commands = path["commands"].as_array().unwrap();
            assert!(
                commands.iter().all(|command| command["kind"] == "go"),
                "{question} k = {k}: {path}"
            );
        }
    }
}

/// A violation in the initial state has depth 0 and no behaviors.
#[test]
fn a_sat_witness_in_the_initial_state_has_depth_zero() {
    let model = growing(2, "invariant Started { some done }");
    let (sat, _) = sat_witness(&model, "Started");
    assert_eq!(sat.depth, Some(0));
    let Some(Trace::Path(path)) = &sat.trace else {
        unreachable!()
    };
    assert_eq!(path["commands"], json!([]));
}

/// Negative and empty answers carry neither a depth nor a path.
#[test]
fn a_sat_answer_without_a_witness_has_no_trace() {
    let model = growing(
        2,
        "invariant Small { #done < 3 }\nreachable Full { #done = 3 }",
    );
    for question in ["Small", "Full"] {
        let sat = ask(&model, question, "sat");
        assert!(
            matches!(sat.verdict, Verdict::Holds | Verdict::Unreachable),
            "{sat:?}"
        );
        assert_eq!((sat.depth, &sat.trace), (None, &None), "{sat:?}");
    }
}

fn fixture(name: &str) -> String {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/named-members")
        .join(name)
        .to_string_lossy()
        .into_owned()
}

/// Behaviors with parameters over named members and an unnamed atom: the
/// path names the arguments as the other checkers do.
#[test]
fn a_sat_path_names_the_arguments_of_parameterized_behaviors() {
    let path = fixture("named-sat.ideal");
    let (model, _) = idealis_check::project::load_configurable_model_source(&path).unwrap();
    let model = model.configured("three").unwrap().into_model();
    for (question, depth) in [
        ("H1First", 1),
        ("UnnamedFirst", 1),
        ("NamedFirst", 1),
        ("AllRead", 3),
        ("AtMostTwo", 3),
    ] {
        let (sat, _) = sat_witness(&model, question);
        assert_eq!(sat.depth, Some(depth), "{question}: {sat:?}");
        let Some(Trace::Path(trace)) = &sat.trace else {
            unreachable!()
        };
        let first = &trace["commands"][0];
        assert_eq!(first["kind"], "readFirst", "{question}: {trace}");
        let handler = first["h"].as_str().unwrap_or_default();
        let expected: &[&str] = match question {
            "H1First" => &["H1"],
            "UnnamedFirst" | "NamedFirst" => &["Handler0"],
            _ => &["H1", "H2", "Handler0"],
        };
        assert!(expected.contains(&handler), "{question}: {trace}");
    }
}

/// Two parameters, an enum argument and a binary relation; a step that
/// breaks a declaration is the last of a Declarations witness.
#[test]
fn a_sat_path_binds_every_parameter_and_ends_at_a_broken_declaration() {
    let model = idealis_model::parse(
        "model Paint {\n\
         enum Color = Red | Blue\n\
         entity Slot\n\
         var paint: Slot -> lone Color\n\
         init { no paint }\n\
         behavior put(s: Slot, c: Color) { guard { no s.paint } update { paint = paint + s -> c } }\n\
         behavior both(s: Slot) { guard { some s.paint } update { paint = paint + s -> Red + s -> Blue } }\n\
         reachable TwoBlue { #paint = 2 and Slot.paint = Blue }\n\
         scope Slot = 2, steps = 3\n}\n",
    )
    .unwrap();
    let (sat, _) = sat_witness(&model, "TwoBlue");
    assert_eq!(sat.depth, Some(2), "{sat:?}");
    let Some(Trace::Path(trace)) = &sat.trace else {
        unreachable!()
    };
    for command in trace["commands"].as_array().unwrap() {
        assert_eq!(command["kind"], "put", "{trace}");
        assert_eq!(command["c"], "Blue", "{trace}");
    }
    // SAT's instance need not be the shortest: any `put` may come first.
    let (sat, _) = sat_witness(&model, idealis_model::DECLARATIONS);
    let Some(Trace::Path(trace)) = &sat.trace else {
        unreachable!()
    };
    let commands = trace["commands"].as_array().unwrap();
    assert_eq!(commands.last().unwrap()["kind"], "both", "{trace}");
}

/// A composition's behaviors keep the names the flattened model gives the
/// instances' behaviors, as in the other checkers' witnesses.
#[test]
fn a_sat_path_through_a_composition_uses_its_behavior_names() {
    let directory: PathBuf =
        std::env::temp_dir().join(format!("idealis-sat-trace-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    for (name, text) in [
        ("types.ideal", "export enum Request = R1 | R2\n"),
        (
            "queue.ideal",
            "import { Request } from \"./types.ideal\"\n\
             export model Queue {\n\
               var sent: set Request\n\
               init { no sent }\n\
               behavior send(r: Request) {\n\
                 guard { r not in sent }\n\
                 update { sent = sent + r }\n\
               }\n\
             }\n",
        ),
        (
            "system.ideal",
            "model Pair {\n\
             import { Request } from \"./types.ideal\"\n\
             import { Queue } from \"./queue.ideal\"\n\
             instance left = Queue\n\
             instance right = Queue\n\
             reachable BothFull { left.sent = Request and right.sent = Request }\n\
             invariant LeftShort { #left.sent < 2 }\n\
             scope steps = 4\n}\n",
        ),
    ] {
        std::fs::write(directory.join(name), text).unwrap();
    }
    let path = directory.join("system.ideal");
    let (model, _) = idealis_check::project::load_model_source(path.to_str().unwrap()).unwrap();
    let behaviors: Vec<&str> = model.actions.iter().map(|a| a.name.as_str()).collect();
    for (question, depth) in [("BothFull", 4), ("LeftShort", 2)] {
        let (sat, _) = sat_witness(&model, question);
        assert_eq!(sat.depth, Some(depth), "{question}: {sat:?}");
        let Some(Trace::Path(trace)) = &sat.trace else {
            unreachable!()
        };
        for command in trace["commands"].as_array().unwrap() {
            let kind = command["kind"].as_str().unwrap();
            assert!(behaviors.contains(&kind), "{question}: {kind} in {trace}");
        }
    }
}

/// An instance step that no behavior makes is reported as such, not as an
/// empty or shortened path.
#[test]
fn an_undecodable_step_is_reported_in_the_answer() {
    let model = growing(2, "invariant Below { #done < 2 }");
    let question = idealis_check::Question {
        name: "Below".into(),
        kind: idealis_check::Kind::Invariant,
    };
    // Two atoms added in one transition: no single `go` does that.
    let state = |atoms: &[&str]| {
        std::collections::BTreeMap::from([(
            "r_done".to_owned(),
            atoms
                .iter()
                .map(|atom| vec!["World$0".to_owned(), (*atom).to_owned()])
                .collect::<Vec<_>>(),
        )])
    };
    let instance = ralloy::Instance {
        signatures: std::collections::BTreeMap::from([
            ("World".to_owned(), vec!["World$0".to_owned()]),
            (
                "s_W".to_owned(),
                (0..4).map(|i| format!("s_W${i}")).collect(),
            ),
        ]),
        fields: std::collections::BTreeMap::new(),
        trace: vec![
            state(&[]),
            state(&["s_W$0", "s_W$1"]),
            state(&["s_W$0", "s_W$1"]),
        ],
        back: Some(2),
    };
    let decoded = idealis_check::conform::sat_trace(&model, &question, &instance);
    let error = decoded.expect_err("no behavior adds two atoms");
    assert!(error.contains("step 1"), "{error}");
    assert!(error.contains("no behavior"), "{error}");
}

/// A transition property is checked on every step within the bound up to
/// the largest `steps` SAT accepts, and the counterexample replays within
/// that bound (review of #302).
#[test]
fn a_transition_violation_replays_up_to_the_largest_bound() {
    for steps in [16, 17, 31] {
        let source = format!(
            "model Wrap2 {{\n\
             enum K = A | B | C | D\n\
             var cur: one K\n\
             init {{ cur = A }}\n\
             behavior step(k: K) {{ guard {{ k != cur }} update {{ cur = k }} }}\n\
             transition NeverBackToA on step {{ k != A }}\n\
             scope steps = {steps}\n}}\n"
        );
        let model = idealis_model::parse(&source).unwrap();
        let sat = ask(&model, "NeverBackToA", "sat");
        assert_eq!(
            (sat.verdict.clone(), sat.coverage),
            (Verdict::Violated, Coverage::Bounded { steps }),
            "steps = {steps}: {sat:?}"
        );
        let depth = sat
            .depth
            .unwrap_or_else(|| panic!("steps = {steps}: {sat:?}"));
        assert!((2..=steps).contains(&depth), "steps = {steps}: {sat:?}");
        let report = replay(&model, "NeverBackToA", &sat)
            .unwrap_or_else(|error| panic!("steps = {steps}: {error}"));
        assert_eq!(report["status"], "verified", "steps = {steps}: {report}");
        assert_eq!(report["depth"], json!(depth), "steps = {steps}: {report}");
    }
}
