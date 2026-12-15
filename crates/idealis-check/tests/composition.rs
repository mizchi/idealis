//! Composition written in `.ideal` itself: `import`, `export model`, ports,
//! `instance` and `connect` link to the same model as a hand-linked file
//! (plan 0164).
use idealis_check::project;
use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn fixture(name: &str) -> String {
    root()
        .join("fixtures/composition/stores")
        .join(name)
        .to_string_lossy()
        .into_owned()
}

fn verdicts(path: &str) -> Vec<(String, String)> {
    let (model, _) = project::load_model_source(path).unwrap_or_else(|error| panic!("{error}"));
    idealis_check::questions(&model)
        .into_iter()
        .map(|question| {
            let report = idealis_check::check(
                &model,
                &question.name,
                &idealis_check::Selection::Named("reference".into()),
                idealis_check::Budget::default(),
            )
            .unwrap();
            (question.name, format!("{:?}", report.answers[0].verdict))
        })
        .collect::<std::collections::BTreeMap<_, _>>()
        .into_iter()
        .collect()
}

/// A copy of the fixture directory with one file replaced.
fn variant(file: &str, from: &str, to: &str) -> String {
    variants(&[(file, from, to)])
}

/// A copy of the fixture directory with each `(file, from, to)` applied, in
/// its own directory. A file that is not in the fixture is created with `to`.
fn variants(changes: &[(&str, &str, &str)]) -> String {
    static CALLS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let call = CALLS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let directory =
        std::env::temp_dir().join(format!("idealis-composition-{}-{call}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    for entry in std::fs::read_dir(root().join("fixtures/composition/stores")).unwrap() {
        let entry = entry.unwrap();
        std::fs::copy(entry.path(), directory.join(entry.file_name())).unwrap();
    }
    for (file, from, to) in changes {
        let path = directory.join(file);
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => {
                assert!(text.contains(from), "{file}: {from}");
                text.replace(from, to)
            }
            Err(_) => (*to).to_owned(),
        };
        std::fs::write(path, text).unwrap();
    }
    directory
        .join("system.ideal")
        .to_string_lossy()
        .into_owned()
}

fn run(args: &[&str]) -> (Option<i32>, String, String) {
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_idealis-check"))
        .args(args)
        .output()
        .unwrap();
    (
        output.status.code(),
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}

fn error(path: &str) -> String {
    match project::load_model_source(path) {
        Ok(_) => panic!("{path} loaded"),
        Err(error) => error,
    }
}

#[test]
fn a_composition_links_to_the_hand_linked_model() {
    let composed = verdicts(&fixture("system.ideal"));
    assert_eq!(composed, verdicts(&fixture("flat.ideal")));
    assert!(composed.iter().any(|(name, _)| name == "east_WithinHead"));
    assert!(
        composed
            .iter()
            .any(|(name, _)| name == "eastDelivery_SeenCommitted")
    );
}

#[test]
fn exported_behaviors_are_the_public_operations() {
    let (_, exports) = project::load_public_binding_source(&fixture("system.ideal")).unwrap();
    assert_eq!(exports.into_iter().collect::<Vec<_>>(), ["east_commit"]);
}

#[test]
fn component_contracts_are_checked_on_the_linked_model() {
    let report = project::check_contracts(
        &fixture("system.ideal"),
        idealis_model::reference::SearchBudget::for_states(100_000),
    )
    .unwrap();
    let east = &report["components"]["east"];
    assert_eq!(
        east["guarantees"][0]["check"], "east_WithinHead",
        "{report}"
    );
    assert_eq!(east["exercises"][0]["check"], "east_CanCommit", "{report}");
    assert_eq!(east["status"], "matched");
}

#[test]
fn a_read_port_cannot_be_written_and_the_error_points_at_the_component() {
    let path = variant(
        "delivery.ideal",
        "update { seen = seen + r }",
        "update {\n      seen = seen + r\n      receipt = none\n    }",
    );
    let message = error(&path);
    assert!(message.contains("delivery.ideal:9:"), "{message}");
    assert!(message.contains("cannot write eastReceipt"), "{message}");
}

#[test]
fn every_port_is_connected() {
    let path = variant(
        "system.ideal",
        "connect eastDelivery.receipt <- eastReceipt\n",
        "",
    );
    let message = error(&path);
    assert!(
        message.contains("eastDelivery is missing port receipt"),
        "{message}"
    );
}

#[test]
fn a_type_error_in_a_component_points_at_its_file() {
    let path = variant("storage.ideal", "head < 2 }", "head < R1 }");
    let message = error(&path);
    assert!(message.contains("storage.ideal:10:"), "{message}");
}

#[test]
fn a_read_port_can_follow_another_instance_state() {
    let path = variant(
        "system.ideal",
        "invariant HeadBounded",
        "instance audit = Audit\nconnect audit.head <- east.head\nimport { Audit } from \"./audit.ideal\"\ninvariant HeadBounded",
    );
    let directory = Path::new(&path).parent().unwrap();
    std::fs::write(
        directory.join("audit.ideal"),
        "export model Audit {\n  port read head: one Nat\n  var peak: one Nat\n  init { peak = 0 }\n  behavior note() {\n    guard { peak < head }\n    update { peak = head }\n  }\n  invariant PeakBelowHead { peak <= head }\n}\n",
    )
    .unwrap();
    let composed = verdicts(&path);
    assert!(
        composed.contains(&("audit_PeakBelowHead".into(), "Holds".into())),
        "{composed:?}"
    );
}

#[test]
fn an_eventually_always_property_in_a_component_takes_the_instance_name() {
    // `variant` names its directory by the lengths of the replacement, so
    // the comment keeps it apart from the other audit test's.
    let path = variant(
        "system.ideal",
        "invariant HeadBounded",
        "// eventually always\ninstance audit = Audit\nconnect audit.head <- east.head\nimport { Audit } from \"./audit.ideal\"\ninvariant HeadBounded",
    );
    let directory = Path::new(&path).parent().unwrap();
    std::fs::write(
        directory.join("audit.ideal"),
        "export model Audit {\n  port read head: one Nat\n  var peak: one Nat\n  init { peak = 0 }\n  behavior note() {\n    guard { peak < head }\n    update { peak = head }\n  }\n  eventually always Settles with {} { peak = head }\n}\n",
    )
    .unwrap();
    let (model, _) = project::load_model_source(&path).unwrap_or_else(|error| panic!("{error}"));
    let temporal: Vec<_> = model
        .temporal
        .iter()
        .map(|check| (check.name.as_str(), check.always))
        .collect();
    assert_eq!(temporal, [("audit_Settles", true)]);
}

#[test]
fn a_write_port_must_bind_a_variable_of_the_composition() {
    let path = variant(
        "system.ideal",
        "connect east.receipt <- eastReceipt",
        "connect east.receipt <- eastDelivery.seen",
    );
    let message = error(&path);
    assert!(message.contains("system.ideal:"), "{message}");
    assert!(
        message.contains("east.receipt is a write port"),
        "{message}"
    );
}

#[test]
fn an_unexported_name_cannot_be_imported() {
    let path = variant("types.ideal", "export enum Request", "enum Request");
    let message = error(&path);
    assert!(
        message.contains("types.ideal does not export Request"),
        "{message}"
    );
}

/// Models that only name something `connect`, `instance` or `export` are not
/// compositions, and load as they did before the composition syntax.
#[test]
fn names_that_match_composition_keywords_stay_plain_models() {
    let directory = std::env::temp_dir().join(format!("plain-keywords-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    for (name, source) in [
        (
            "behavior.ideal",
            "model Conn\nvar up: one Bool\ninit { up = false }\nbehavior connect() { guard { up = false } update { up = true } }\nbehavior export() { update { up = false } }\nreachable Up { up = true }\nscope steps = 2\n",
        ),
        (
            "member.ideal",
            "model Kinds\nenum Kind = instance | template | export | connect\nvar kind: one Kind\ninit { kind = instance }\nbehavior pick(k: Kind) { update { kind = k } }\nreachable Exported { kind = export }\nscope steps = 2\n",
        ),
    ] {
        let path = directory.join(name).to_string_lossy().into_owned();
        std::fs::write(&path, source).unwrap();
        assert!(!project::is_composition_file(&path), "{name}");
        project::load_model_source(&path).unwrap_or_else(|error| panic!("{name}: {error}"));
    }
    for example in [
        "examples/model-patterns/subscriptions/delivery-race.ideal",
        "examples/model-patterns/stream-terminal/event-source.ideal",
    ] {
        let path = root().join(example).to_string_lossy().into_owned();
        project::load_model_source(&path).unwrap_or_else(|error| panic!("{example}: {error}"));
    }
}

/// `explain` points at the component's file and line and writes its names
/// as the composition does (issue #227).
#[test]
fn explain_on_a_composition_points_at_the_component_line() {
    let path = variant(
        "storage.ideal",
        "guard { no request.receipt, head < 2 }",
        "guard { head < 9 }",
    );
    let storage = Path::new(&path).with_file_name("storage.ideal");
    let (code, stdout, stderr) = run(&["explain", &path]);
    assert_eq!(code, Some(1), "{stdout}{stderr}");
    assert!(
        stdout.contains(&format!("--> {}:10:", storage.display())),
        "{stdout}"
    );
    assert!(stdout.contains("10 |     guard { head < 9 }"), "{stdout}");
    assert!(
        stdout.contains("`east.commit(request = R1)` sets `eastReceipt`"),
        "{stdout}"
    );
    assert!(!stdout.contains("east_"), "{stdout}");
}

#[test]
fn explain_names_a_component_state_and_its_declaration_as_written() {
    let path = variant(
        "storage.ideal",
        "      head = next",
        "      head = {head, next}",
    );
    let (code, stdout, stderr) = run(&["explain", &path]);
    assert_eq!(code, Some(1), "{stdout}{stderr}");
    assert!(
        stdout.contains(
            "`east.commit(request = R1)` leaves `east.head` = {0, 1}, breaking `var head: one Nat`"
        ),
        "{stdout}"
    );
    assert!(stdout.contains("storage.ideal:10:"), "{stdout}");
    assert!(!stdout.contains("east_"), "{stdout}");
}

/// A newtype has no braces of its own; the braces of a later declaration do
/// not give it fields (issue #227).
#[test]
fn a_newtype_does_not_take_the_fields_of_a_later_block() {
    let path = variant(
        "types.ideal",
        "export enum Request = R1 | R2\n",
        "export enum Request = R1 | R2\nexport data Level = Nat\nfact { all seen: Request | seen = seen }\n",
    );
    assert_eq!(verdicts(&path), verdicts(&fixture("system.ideal")));
    let path = variant(
        "types.ideal",
        "export enum Request = R1 | R2\n",
        "export enum Request = R1 | R2\nexport record Pair { seen: Request }\n",
    );
    let message = error(&path);
    assert!(
        message.contains("delivery.ideal:6:7: seen is both a record field and a name of Delivery"),
        "{message}"
    );
}

/// The files of a composition in their own directory; returns its path.
fn files(name: &str, files: &[(&str, &str)]) -> PathBuf {
    let directory =
        std::env::temp_dir().join(format!("idealis-composition-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    for (file, text) in files {
        std::fs::write(directory.join(file), text).unwrap();
    }
    directory
}

/// `(question, checker, verdict, coverage, depth)` of `--checker all`.
fn all_checkers(path: &Path) -> Vec<(String, String, String, String, String)> {
    let (code, stdout, stderr) = run(&[path.to_str().unwrap(), "--checker", "all"]);
    let reports: serde_json::Value =
        serde_json::from_str(&stdout).unwrap_or_else(|_| panic!("exit {code:?}: {stdout}{stderr}"));
    let mut rows: Vec<_> = reports
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|report| report["answers"].as_array().unwrap().clone())
        .map(|answer| {
            (
                answer["question"].to_string(),
                answer["checker"].to_string(),
                answer["verdict"].to_string(),
                answer["coverage"]["kind"].to_string(),
                answer["depth"].to_string(),
            )
        })
        .collect();
    rows.sort();
    rows
}

const OWNERS: &str = "export enum Person = P1 | P2
export enum Item = I1 | I2

export model Owners {
  var owner: Item -> lone Person
  init { no owner }

  export behavior give(i: Item, who: Person) {
    guard { no i.owner, all p: Person | p = who implies no owner.p }
    update { owner = owner ++ i -> who }
  }

  reachable TwoGiven { #owner = 2 }
  reachable EveryoneOwns { all p: Person | some owner.p }
  invariant NotEveryone { not (all p: Person | some owner.p) }
}
";

const OWNERS_FLAT: &str = "model Sys
enum Person = P1 | P2
enum Item = I1 | I2
DECLARATION
var a_owner: Item -> lone Person
init { no a_owner }
behavior a_give(i: Item, who: Person) {
  guard { no i.a_owner, all a_p: Person | a_p = who implies no a_owner.a_p }
  update { a_owner = a_owner ++ i -> who }
}
reachable a_TwoGiven { #a_owner = 2 }
reachable a_EveryoneOwns { all a_p: Person | some a_owner.a_p }
invariant a_NotEveryone { not (all a_p: Person | some a_owner.a_p) }
scope steps = 3
";

/// A component's quantifier variables are its own: a declaration of the
/// composition with the same name neither clashes with them nor is read in
/// their place, also right of `.` (issue #227, review of #291).
#[test]
fn a_quantifier_of_a_component_may_have_a_name_of_the_composition() {
    for (name, declaration, import) in [
        ("state", "var p: one Person\ninit { p = P1 }", ""),
        (
            "type",
            "type p = Person\nvar seen: set p\ninit { no seen }",
            "",
        ),
        (
            "member",
            "var l: one Letter\ninit { l = p }",
            "import { Letter } from \"./letters.ideal\"\n",
        ),
    ] {
        let directory = files(
            &format!("quantifier-{name}"),
            &[
                ("comp.ideal", OWNERS),
                ("letters.ideal", "export enum Letter = p | q\n"),
                (
                    "system.ideal",
                    &format!(
                        "model Sys\nimport {{ Person, Item, Owners }} from \"./comp.ideal\"\n{import}{declaration}\ninstance a = Owners\nscope steps = 3\n"
                    ),
                ),
                (
                    "flat.ideal",
                    &OWNERS_FLAT.replace(
                        "DECLARATION",
                        &if import.is_empty() {
                            declaration.to_owned()
                        } else {
                            format!("enum Letter = p | q\n{declaration}")
                        },
                    ),
                ),
            ],
        );
        assert_eq!(
            all_checkers(&directory.join("system.ideal")),
            all_checkers(&directory.join("flat.ideal")),
            "{name}"
        );
    }
}

/// A quantifier of a component may share its name with a named member of a
/// sig that the composition declares (#276).
#[test]
fn a_quantifier_of_a_component_may_have_the_name_of_a_named_member() {
    let path = variants(&[
        (
            "types.ideal",
            "export enum Request = R1 | R2\n",
            "export enum Request = R1 | R2\nexport sig Handler { H1, H2 }\n",
        ),
        (
            "storage.ideal",
            "all r: Request | some r.receipt implies r.receipt <= head",
            "all H1: Request | some H1.receipt implies H1.receipt <= head",
        ),
    ]);
    assert_eq!(verdicts(&path), verdicts(&fixture("system.ideal")));
}

const COUNTER: &str = "import { Request } from \"./types.ideal\"

export model Counter {
  port write out: Request -> lone Nat
  var n: one Nat
  init { n = 0 }

  export behavior bump(r: Request) {
    guard { no r.out }
    update {
      n = n + 2
      out = out ++ r -> n
    }
  }
}
";

const COUNTERS: &str = "model Sys
import { Request } from \"./types.ideal\"
import { Counter } from \"./counter.ideal\"

var r: one Nat
var o: Request -> lone Nat
var p: Request -> lone Nat
init { r = 0, no o, no p }

instance a = Counter
instance b = Counter
connect a.out <- o
connect b.out <- p

reachable Bumped { some o }
invariant Small { a.n <= 3 }
scope Int = 0..3, steps = 4
";

/// Two instances of `Counter` whose parameter `r` is also a state of the
/// composition, and the same model linked by hand.
fn counters(name: &str) -> PathBuf {
    files(
        name,
        &[
            ("types.ideal", "export enum Request = R1 | R2\n"),
            ("counter.ideal", COUNTER),
            ("system.ideal", COUNTERS),
            (
                "flat.ideal",
                "model Sys
enum Request = R1 | R2
var r: one Nat
var o: Request -> lone Nat
var p: Request -> lone Nat
init { r = 0, no o, no p }
var a_n: one Nat
init { a_n = 0 }
behavior a_bump(a_r: Request) {
  guard { no a_r.o }
  update {
    a_n = a_n + 2
    o = o ++ a_r -> a_n
  }
}
var b_n: one Nat
init { b_n = 0 }
behavior b_bump(b_r: Request) {
  guard { no b_r.p }
  update {
    b_n = b_n + 2
    p = p ++ b_r -> b_n
  }
}
reachable Bumped { some o }
invariant Small { a_n <= 3 }
scope Int = 0..3, steps = 4
",
            ),
        ],
    )
}

/// A component's parameter may have the name of a declaration of the
/// composition: the composition checks like the model linked by hand
/// (issue #227, review of #291).
#[test]
fn a_parameter_of_a_component_may_have_a_name_of_the_composition() {
    let directory = counters("parameter-verdicts");
    assert_eq!(
        all_checkers(&directory.join("system.ideal")),
        all_checkers(&directory.join("flat.ideal"))
    );
    let system = std::fs::read_to_string(fixture("system.ideal")).unwrap();
    let flat = std::fs::read_to_string(fixture("flat.ideal")).unwrap();
    let path = variants(&[
        ("system.ideal", &system, &system.replace("eastReceipt", "r")),
        (
            "flat.ideal",
            &flat,
            &flat
                .replace(
                    "eastDelivery_see(r: Request)",
                    "eastDelivery_see(eastDelivery_r: Request)",
                )
                .replace(
                    "guard { some r.eastReceipt, r not in eastDelivery_seen }",
                    "guard { some eastDelivery_r.r, eastDelivery_r not in eastDelivery_seen }",
                )
                .replace(
                    "eastDelivery_seen = eastDelivery_seen + r }",
                    "eastDelivery_seen = eastDelivery_seen + eastDelivery_r }",
                )
                .replace("all r: Request", "all east_r: Request")
                .replace(
                    "some r.eastReceipt implies r.eastReceipt",
                    "some east_r.r implies east_r.r",
                )
                .replace(
                    "r in eastDelivery_seen implies some r.eastReceipt",
                    "east_r in eastDelivery_seen implies some east_r.r",
                )
                .replace("eastReceipt", "r"),
        ),
    ]);
    let directory = Path::new(&path).parent().unwrap();
    assert_eq!(
        all_checkers(&directory.join("system.ideal")),
        all_checkers(&directory.join("flat.ideal"))
    );
}

/// A parameter may also have the name of a type or of an enum member that
/// the composition declares (review of #291).
#[test]
fn a_parameter_of_a_component_may_have_the_name_of_a_type_or_member() {
    let owners = "export enum Person = P1 | P2
export enum Item = I1 | I2

export model Owners {
  var owner: Item -> lone Person
  init { no owner }

  export behavior give(i: Item, p: Person) {
    guard { no i.owner, no owner.p }
    update { owner = owner ++ i -> p }
  }

  reachable TwoGiven { #owner = 2 }
  reachable EveryoneOwns { all p: Person | some owner.p }
}
";
    let flat = "model Sys
enum Person = P1 | P2
enum Item = I1 | I2
DECLARATION
var a_owner: Item -> lone Person
init { no a_owner }
behavior a_give(i: Item, a_p: Person) {
  guard { no i.a_owner, no a_owner.a_p }
  update { a_owner = a_owner ++ i -> a_p }
}
reachable a_TwoGiven { #a_owner = 2 }
reachable a_EveryoneOwns { all a_p: Person | some a_owner.a_p }
scope steps = 3
";
    for (name, declaration, import) in [
        ("state", "var p: one Person\ninit { p = P1 }", ""),
        (
            "type",
            "type p = Person\nvar seen: set p\ninit { no seen }",
            "",
        ),
        (
            "member",
            "var l: one Letter\ninit { l = p }",
            "import { Letter } from \"./letters.ideal\"\n",
        ),
    ] {
        let directory = files(
            &format!("parameter-{name}"),
            &[
                ("comp.ideal", owners),
                ("letters.ideal", "export enum Letter = p | q\n"),
                (
                    "system.ideal",
                    &format!(
                        "model Sys\nimport {{ Person, Item, Owners }} from \"./comp.ideal\"\n{import}{declaration}\ninstance a = Owners\nscope steps = 3\n"
                    ),
                ),
                (
                    "flat.ideal",
                    &flat.replace(
                        "DECLARATION",
                        &if import.is_empty() {
                            declaration.to_owned()
                        } else {
                            format!("enum Letter = p | q\n{declaration}")
                        },
                    ),
                ),
            ],
        );
        let system = directory.join("system.ideal");
        assert_eq!(
            all_checkers(&system),
            all_checkers(&directory.join("flat.ideal")),
            "{name}"
        );
        let (_, witness, stderr) = run(&["witness", system.to_str().unwrap(), "a_TwoGiven"]);
        let witness: serde_json::Value =
            serde_json::from_str(&witness).unwrap_or_else(|_| panic!("{name}: {stderr}"));
        assert_eq!(
            witness["trace"]["commands"][0],
            serde_json::json!({"kind": "a_give", "i": "I1", "p": "P1"}),
            "{name}"
        );
    }
}

/// What users read and bind to shows a renamed parameter under the name its
/// component writes: `explain`, witnesses, generated bindings, the IR and
/// validation requests (review of #291).
#[test]
fn a_renamed_parameter_keeps_its_written_name_in_every_output() {
    let directory = counters("parameter-outputs");
    let system = directory.join("system.ideal");
    let system = system.to_str().unwrap();
    let output = |args: &[&str]| {
        let (code, stdout, stderr) = run(args);
        assert!(code.is_some(), "{stderr}");
        stdout + &stderr
    };
    let explained = output(&["explain", system]);
    assert!(
        explained.contains("path from the initial state: a.bump(r = R1) -> a.bump(r = R2)"),
        "{explained}"
    );
    let json: serde_json::Value =
        serde_json::from_str(&output(&["explain", system, "--format", "json"])).unwrap();
    assert_eq!(
        json[0]["subject"]["arguments"],
        serde_json::json!([["r", "R2"]])
    );
    assert_eq!(
        json[0]["trace"][0]["arguments"],
        serde_json::json!([["r", "R1"]])
    );
    let witness: serde_json::Value =
        serde_json::from_str(&output(&["witness", system, "Bumped"])).unwrap();
    assert_eq!(
        witness["trace"]["commands"][0],
        serde_json::json!({"kind": "a_bump", "r": "R1"})
    );
    let typescript = output(&["generate", system, "typescript", "--public"]);
    assert!(
        typescript.contains("{ readonly kind: \"a_bump\"; readonly r: Request }"),
        "{typescript}"
    );
    for target in ["rust", "go", "moonbit", "schema"] {
        let generated = output(&["generate", system, target, "--public"]);
        assert!(!generated.contains("a_r"), "{target}: {generated}");
    }
    let ir: serde_json::Value = serde_json::from_str(&output(&["generate", system, "ir"])).unwrap();
    let bump = ir["actions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|action| action["name"] == "a_bump")
        .unwrap();
    assert_eq!(
        bump["params"],
        serde_json::json!([{"name": "a_r", "sort": "Request", "written": "r"}])
    );
    let request = directory.join("request.json");
    std::fs::write(
        &request,
        r#"{"config": {}, "initial": {"r": 0, "o": {"R1": null, "R2": null}, "p": {"R1": null, "R2": null}, "a_n": 0, "b_n": 0}, "command": {"kind": "a_bump", "r": "R1"}}"#,
    )
    .unwrap();
    let validated = output(&["validate", system, request.to_str().unwrap()]);
    assert!(validated.contains("\"a_n\":2"), "{validated}");
}

/// The IR of a composition keeps the written names of renamed parameters,
/// and checking it gives what checking the composition gives.
#[test]
fn the_ir_of_a_composition_round_trips_written_parameters() {
    let directory = counters("parameter-ir");
    let system = directory.join("system.ideal");
    let (code, ir, stderr) = run(&["generate", system.to_str().unwrap(), "ir"]);
    assert_eq!(code, Some(0), "{stderr}");
    let path = directory.join("system.ir.json");
    std::fs::write(&path, &ir).unwrap();
    assert_eq!(all_checkers(&path), all_checkers(&system));
    let witness = |path: &Path| run(&["witness", path.to_str().unwrap(), "Bumped"]).1;
    assert!(
        witness(&path).contains("\"r\": \"R1\""),
        "{}",
        witness(&path)
    );
    assert_eq!(witness(&path), witness(&system));
    let request = directory.join("request.json");
    std::fs::write(
        &request,
        r#"{"config": {}, "initial": {"r": 0, "o": {"R1": null, "R2": null}, "p": {"R1": null, "R2": null}, "a_n": 0, "b_n": 0}, "command": {"kind": "a_bump", "r": "R1"}}"#,
    )
    .unwrap();
    let validate = |path: &Path| {
        run(&[
            "validate",
            path.to_str().unwrap(),
            request.to_str().unwrap(),
        ])
    };
    assert_eq!(validate(&path).0, Some(0), "{}", validate(&path).2);
    assert_eq!(validate(&path), validate(&system));
}

/// A declaration of the composition leaves a component's public bindings as
/// they were, also when it renames a parameter internally. A new state is
/// part of `State`, so its own three lines are the only difference.
#[test]
fn an_unrelated_declaration_does_not_change_public_names() {
    let public = |path: &str| {
        let (code, stdout, stderr) = run(&["generate", path, "typescript", "--public"]);
        assert_eq!(code, Some(0), "{stderr}");
        stdout
    };
    let before = public(&fixture("system.ideal"));
    assert!(before.contains("readonly request: Request"), "{before}");
    for declaration in ["unrelated", "request"] {
        let path = variant(
            "system.ideal",
            "invariant HeadBounded",
            &format!(
                "var {declaration}: one Nat\ninit {{ {declaration} = 0 }}\ninvariant HeadBounded"
            ),
        );
        let own = [
            format!("  readonly {declaration}: Nat;"),
            format!("    {declaration}: from_Nat(o.{declaration}),"),
            format!("    {declaration}: to_Nat(x.{declaration}),"),
        ];
        let after = public(&path);
        let rest: String = after
            .split_inclusive('\n')
            .filter(|line| !own.iter().any(|own| line.trim_end() == own))
            .collect();
        assert_eq!(
            after.lines().count(),
            before.lines().count() + 3,
            "{declaration}"
        );
        assert_eq!(rest, before, "{declaration}");
    }
}

#[test]
fn connecting_an_unknown_state_points_at_the_connect_line() {
    let path = variant(
        "system.ideal",
        "connect eastDelivery.receipt <- eastReceipt",
        "connect eastDelivery.receipt <- nosuch",
    );
    let message = error(&path);
    assert!(
        message.contains("system.ideal:12:1: unknown state nosuch"),
        "{message}"
    );
}

/// An instance names a model that its file declares or imports (issue
/// #227), and models of the same name in other files do not clash.
#[test]
fn an_instance_names_a_model_its_file_imports() {
    let path = variants(&[
        (
            "system.ideal",
            "import { Delivery } from \"./delivery.ideal\"\n",
            "",
        ),
        (
            "storage.ideal",
            "import { Request }",
            "import { Delivery } from \"./delivery.ideal\"\nimport { Request }",
        ),
    ]);
    let message = error(&path);
    assert!(
        message.contains("system.ideal:9:1: unknown model Delivery"),
        "{message}"
    );
    let path = variants(&[
        (
            "other.ideal",
            "",
            "export model Storage {\n  var count: one Nat\n  init { count = 0 }\n}\n",
        ),
        (
            "delivery.ideal",
            "import { Request }",
            "import { Storage } from \"./other.ideal\"\nimport { Request }",
        ),
    ]);
    assert_eq!(verdicts(&path), verdicts(&fixture("system.ideal")));
    let path = variants(&[
        (
            "other.ideal",
            "",
            "export model Storage {\n  var count: one Nat\n  init { count = 0 }\n}\n",
        ),
        (
            "system.ideal",
            "import { Delivery }",
            "import { Storage } from \"./other.ideal\"\nimport { Delivery }",
        ),
    ]);
    let message = error(&path);
    assert!(
        message.contains("system.ideal:4:1: duplicate model Storage"),
        "{message}"
    );
}
