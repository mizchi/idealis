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
            "model Conn {\n  var up: one Bool\n  init { up = false }\n  behavior connect() { guard { up = false } update { up = true } }\n  behavior export() { update { up = false } }\n  reachable Up { up = true }\n  scope steps = 2\n}\n",
        ),
        (
            "member.ideal",
            "model Kinds {\n  enum Kind = instance | template | export | connect\n  var kind: one Kind\n  init { kind = instance }\n  behavior pick(k: Kind) { update { kind = k } }\n  reachable Exported { kind = export }\n  scope steps = 2\n}\n",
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
        "export enum Request = R1 | R2\nexport data Pair = { seen: Request }\n",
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

/// `(question, checker, verdict, coverage, depth)` of `--checker all`. A
/// model that does not load, has no answers or gets a checker error fails
/// the test: agreement of two failed runs checks nothing.
fn all_checkers(path: &Path) -> Vec<(String, String, String, String, String)> {
    all_checkers_with(path, &[])
}

/// `all_checkers` with more arguments. A question that no checker answers
/// definitively also fails the test: two runs that both give `unknown`, or
/// `empty` for a model with no initial state, agree without checking the
/// question.
fn all_checkers_with(
    path: &Path,
    arguments: &[&str],
) -> Vec<(String, String, String, String, String)> {
    let mut command = vec![path.to_str().unwrap(), "--checker", "all"];
    command.extend(arguments);
    let (code, stdout, stderr) = run(&command);
    assert!(
        matches!(code, Some(0 | 1 | 3)),
        "exit {code:?}: {stdout}{stderr}"
    );
    let reports: serde_json::Value =
        serde_json::from_str(&stdout).unwrap_or_else(|_| panic!("exit {code:?}: {stdout}{stderr}"));
    let mut rows: Vec<_> = reports
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|report| report["answers"].as_array().unwrap().clone())
        .map(|answer| {
            assert_ne!(answer["verdict"], "error", "{}: {answer}", path.display());
            (
                answer["question"].to_string(),
                answer["checker"].to_string(),
                answer["verdict"].to_string(),
                answer["coverage"].to_string(),
                answer["depth"].to_string(),
            )
        })
        .collect();
    assert!(!rows.is_empty(), "{}: no answers", path.display());
    let questions: std::collections::BTreeSet<&String> =
        rows.iter().map(|(question, ..)| question).collect();
    for question in questions {
        assert!(
            rows.iter()
                .any(|(answered, _, verdict, ..)| answered == question
                    && !["\"unknown\"", "\"skipped\"", "\"empty\""].contains(&verdict.as_str())),
            "{}: no definitive answer to {question}",
            path.display()
        );
    }
    rows.sort();
    rows
}

#[test]
#[should_panic(expected = "no definitive answer")]
fn agreement_needs_a_definitive_answer() {
    let directory = files(
        "unknown-only",
        &[(
            "flat.ideal",
            // The scope is past Alloy's widest integers, so that SAT does
            // not answer either (#322).
            "model U {
  var n: one Nat
  init { n = 0 }
  behavior inc() { guard { n < 20 } update { n = n + 1 } }
  invariant Small { n < 20 }
  scope Int = 0..20, steps = 5
}\n",
        )],
    );
    all_checkers_with(
        &directory.join("flat.ideal"),
        &["--max-states", "1", "--sat-steps", "1"],
    );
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
}\n";

const OWNERS_FLAT: &str = "model Sys {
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
}\n";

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
                        "model Sys {{\n  import {{ Person, Item, Owners }} from \"./comp.ideal\"\n  {import}{declaration}\n  instance a = Owners\n  scope steps = 3\n}}\n"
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
/// entity that the composition declares (#276).
#[test]
fn a_quantifier_of_a_component_may_have_the_name_of_a_named_member() {
    let path = variants(&[
        (
            "types.ideal",
            "export enum Request = R1 | R2\n",
            "export enum Request = R1 | R2\nexport entity Handler { H1, H2 }\n",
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
}\n";

const COUNTERS: &str = "model Sys {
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
  scope Int = 0..4, steps = 4
}\n";

/// Two instances of `Counter` whose parameter `r` is also a state of the
/// composition, and the same model linked by hand. With `Int = 0..4` every
/// question has a definitive answer; with `0..3` a bump leaves the integer
/// scope.
fn counters(name: &str, int: &str) -> PathBuf {
    let scoped = |text: &str| text.replace("Int = 0..4", &format!("Int = {int}"));
    files(
        name,
        &[
            ("types.ideal", "export enum Request = R1 | R2\n"),
            ("counter.ideal", COUNTER),
            ("system.ideal", &scoped(COUNTERS)),
            (
                "flat.ideal",
                &scoped(
                    "model Sys {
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
  scope Int = 0..4, steps = 4
}\n",
                ),
            ),
        ],
    )
}

/// A component's parameter may have the name of a declaration of the
/// composition: the composition checks like the model linked by hand
/// (issue #227, review of #291).
#[test]
fn a_parameter_of_a_component_may_have_a_name_of_the_composition() {
    let directory = counters("parameter-verdicts", "0..4");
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
}\n";
    let flat = "model Sys {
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
}\n";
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
                        "model Sys {{\n  import {{ Person, Item, Owners }} from \"./comp.ideal\"\n  {import}{declaration}\n  instance a = Owners\n  scope steps = 3\n}}\n"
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
    let directory = counters("parameter-outputs", "0..3");
    let system = directory.join("system.ideal");
    let system = system.to_str().unwrap();
    let output = |args: &[&str]| {
        let (code, stdout, stderr) = run(args);
        // `explain` exits 1 for the violated property it explains; every
        // other command must succeed, or its output proves nothing.
        let expected = if args[0] == "explain" { 1 } else { 0 };
        assert_eq!(code, Some(expected), "{args:?}: {stderr}");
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
    for (target, written) in [
        ("rust", "r: Request"),
        ("go", "r Request"),
        ("moonbit", "r~ : Request"),
    ] {
        let (code, generated, stderr) = run(&["generate", system, target, "--public"]);
        assert_eq!(code, Some(0), "{target}: {stderr}");
        assert!(generated.contains(written), "{target}: {generated}");
        assert!(!generated.contains("a_r"), "{target}: {generated}");
    }
    // The state of the composition is also named `r`, so the commands are
    // read from the schema's `Command` cases, not from its text.
    let schema: serde_json::Value =
        serde_json::from_str(&output(&["generate", system, "schema", "--public"])).unwrap();
    let commands = schema["$defs"]["Command"]["oneOf"].as_array().unwrap();
    for kind in ["a_bump", "b_bump"] {
        let command = commands
            .iter()
            .find(|command| command["properties"]["kind"]["const"] == kind)
            .unwrap_or_else(|| panic!("{kind}: {schema}"));
        assert_eq!(
            command["properties"]["r"],
            serde_json::json!({"$ref": "#/$defs/Request"}),
            "{kind}: {command}"
        );
        assert_eq!(
            command["required"],
            serde_json::json!(["kind", "r"]),
            "{kind}: {command}"
        );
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
    let directory = counters("parameter-ir", "0..4");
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

/// The files of a composition from `(file, text)`, with `flat.ideal` as the
/// same model linked by hand; asserts both check alike and returns the
/// directory.
fn agrees_with_flat(name: &str, files_: &[(&str, &str)]) -> PathBuf {
    let directory = files(name, files_);
    assert_eq!(
        all_checkers(&directory.join("system.ideal")),
        all_checkers(&directory.join("flat.ideal")),
        "{name}"
    );
    directory
}

/// The alternatives of a behavior (`when … includes`, #275) keep its
/// parameter's written name.
#[test]
fn alternatives_of_a_behavior_keep_the_written_parameter_name() {
    let directory = files(
        "parameter-alternatives",
        &[
            (
                "comp.ideal",
                "export enum Request = R1 | R2
export enum Mode = X | Y
export model Batch {
  var seen: set Request
  var mode: one Mode
  init { no seen, mode = X }
  behavior addX(q: Request) {
    update {
      seen = seen + q
      mode = Y
    }
  }
  behavior addY(q: Request) {
    update {
      seen = seen + q
      mode = X
    }
  }
  export behavior batch(r: Request) {
    guard { r not in seen }
    when { mode = X } includes addX(r)
    or when { mode = Y } includes addY(r)
  }
  reachable Both { seen = Request }
}\n",
            ),
            (
                "system.ideal",
                "model Sys {
  import { Request, Mode, Batch } from \"./comp.ideal\"
  var r: one Nat
  init { r = 0 }
  instance a = Batch
  scope Int = 0..3, steps = 3
}\n",
            ),
        ],
    );
    let system = directory.join("system.ideal");
    let system = system.to_str().unwrap();
    let (code, typescript, stderr) = run(&["generate", system, "typescript", "--public"]);
    assert_eq!(code, Some(0), "{stderr}");
    assert!(
        typescript.contains("{ readonly kind: \"a_batch_a_addX\"; readonly r: Request }"),
        "{typescript}"
    );
    let (_, witness, stderr) = run(&["witness", system, "a_Both"]);
    let witness: serde_json::Value =
        serde_json::from_str(&witness).unwrap_or_else(|_| panic!("{stderr}"));
    assert_eq!(
        witness["trace"]["commands"][0],
        serde_json::json!({"kind": "a_batch_a_addX", "r": "R1"})
    );
}

/// A transition property `on` a behavior reads the behavior's parameter,
/// also when the parameter is renamed (review of #291): `p` is the step's
/// argument, not the composition's `rel p`.
#[test]
fn a_transition_reads_the_renamed_parameter_of_its_behavior() {
    agrees_with_flat(
        "parameter-transition",
        &[
            (
                "comp.ideal",
                "export enum Person = P1 | P2
export model Owners {
  var last: lone Person
  init { no last }
  export behavior b(p: Person) { update { last = p } }
  transition OnlyP1 on b { p = P1 }
}\n",
            ),
            (
                "system.ideal",
                "model Sys {
  import { Person, Owners } from \"./comp.ideal\"
  rel p: one Person
  fact { p = P1 }
  instance a = Owners
  scope steps = 2
}\n",
            ),
            (
                "flat.ideal",
                "model Sys {
  enum Person = P1 | P2
  rel p: one Person
  fact { p = P1 }
  var a_last: lone Person
  init { no a_last }
  behavior a_b(a_p: Person) { update { a_last = a_p } }
  transition a_OnlyP1 on a_b { a_p = P1 }
  scope steps = 2
}\n",
            ),
        ],
    );
}

/// A renamed binder binds only where the parser binds it (review of #291):
/// a quantifier ends at the comma before the next formula, and a `let`
/// name is not bound in its own initializer, so both read the
/// composition's `p` there.
#[test]
fn a_renamed_binder_ends_where_its_scope_ends() {
    agrees_with_flat(
        "binder-scope-end",
        &[
            (
                "comp.ideal",
                "export enum Person = P1 | P2
export model Owners {
  var last: lone Person
  init { no last }
  export behavior b(q: Person) { update { last = q } }
  invariant Comma { all p: Person | p in Person, p = P1 }
  transition Let {
    let p = p
    p = P1
  }
}\n",
            ),
            (
                "system.ideal",
                "model Sys {
  import { Person, Owners } from \"./comp.ideal\"
  rel p: one Person
  fact { p = P1 }
  instance a = Owners
  scope steps = 2
}\n",
            ),
            (
                "flat.ideal",
                "model Sys {
  enum Person = P1 | P2
  rel p: one Person
  fact { p = P1 }
  var a_last: lone Person
  init { no a_last }
  behavior a_b(q: Person) { update { a_last = q } }
  invariant a_Comma { all a_p: Person | a_p in Person, p = P1 }
  transition a_Let {
    let a_p = p
    a_p = P1
  }
  scope steps = 2
}\n",
            ),
        ],
    );
}

/// A transition of the composition `on` an instance's behavior reads the
/// behavior's renamed parameter as one of the component does (review of
/// #291); a transition on no behavior still reads the composition's `p`.
#[test]
fn a_root_transition_on_an_instance_behavior_reads_its_renamed_parameter() {
    let directory = agrees_with_flat(
        "root-parameter-transition",
        &[
            (
                "comp.ideal",
                "export enum Person = P1 | P2
export model Owners {
  var last: lone Person
  init { no last }
  export behavior b(p: Person) { update { last = p } }
}\n",
            ),
            (
                "system.ideal",
                "model Sys {
  import { Person, Owners } from \"./comp.ideal\"
  rel p: one Person
  fact { p = P1 }
  instance a = Owners
  transition OnlyP1 on a.b { p = P1 }
  transition Pinned { p = P1 }
  scope steps = 2
}\n",
            ),
            (
                "flat.ideal",
                "model Sys {
  enum Person = P1 | P2
  rel p: one Person
  fact { p = P1 }
  var a_last: lone Person
  init { no a_last }
  behavior a_b(a_p: Person) { update { a_last = a_p } }
  transition OnlyP1 on a_b { a_p = P1 }
  transition Pinned { p = P1 }
  scope steps = 2
}\n",
            ),
        ],
    );
    let rows = all_checkers(&directory.join("system.ideal"));
    assert!(
        rows.iter()
            .any(|(question, _, verdict, ..)| question == "\"OnlyP1\""
                && verdict == "\"violated\""),
        "{rows:?}"
    );
}

/// Renaming a binder leaves the type it is declared with and the domain it
/// ranges over (review of #291): in `b(p: p)` and `all p: p | …` the second
/// `p` is the type.
#[test]
fn renaming_a_binder_keeps_its_type_and_domain() {
    agrees_with_flat(
        "binder-type",
        &[
            (
                "comp.ideal",
                "export enum Person = P1 | P2
export type p = Person
export model Owners {
  var last: lone p
  init { no last }
  export behavior b(p: p) { update { last = p } }
  reachable Some { some last }
  invariant Each { all p: p | p = p }
}\n",
            ),
            (
                "system.ideal",
                "model Sys {
  import { Person, p, Owners } from \"./comp.ideal\"
  instance a = Owners
  scope steps = 2
}\n",
            ),
            (
                "flat.ideal",
                "model Sys {
  enum Person = P1 | P2
  type p = Person
  var a_last: lone p
  init { no a_last }
  behavior a_b(a_p: p) { update { a_last = a_p } }
  reachable a_Some { some a_last }
  invariant a_Each { all a_p: p | a_p = a_p }
  scope steps = 2
}\n",
            ),
        ],
    );
}

/// The internal name of a renamed binder is fresh: a component that also
/// writes `a_p` keeps both parameters apart, under their written names.
#[test]
fn a_renamed_binder_takes_a_name_no_one_wrote() {
    let directory = agrees_with_flat(
        "parameter-fresh",
        &[
            (
                "comp.ideal",
                "export enum Person = P1 | P2
export model Owners {
  var last: lone Person
  init { no last }
  export behavior b(p: Person, a_p: Person) {
    guard { p != a_p }
    update { last = p }
  }
  reachable Some { some last }
}\n",
            ),
            (
                "system.ideal",
                "model Sys {
  import { Person, Owners } from \"./comp.ideal\"
  var p: lone Person
  init { no p }
  instance a = Owners
  scope steps = 2
}\n",
            ),
            (
                "flat.ideal",
                "model Sys {
  enum Person = P1 | P2
  var p: lone Person
  init { no p }
  var a_last: lone Person
  init { no a_last }
  behavior a_b(fresh: Person, a_p: Person) {
    guard { fresh != a_p }
    update { a_last = fresh }
  }
  reachable a_Some { some a_last }
  scope steps = 2
}\n",
            ),
        ],
    );
    let (_, witness, stderr) = run(&[
        "witness",
        directory.join("system.ideal").to_str().unwrap(),
        "a_Some",
    ]);
    let witness: serde_json::Value =
        serde_json::from_str(&witness).unwrap_or_else(|_| panic!("{stderr}"));
    assert_eq!(
        witness["trace"]["commands"][0],
        serde_json::json!({"kind": "a_b", "p": "P1", "a_p": "P2"})
    );

    // A root that also holds `p_1` makes two binders want `a_p_1`; each
    // takes its own name.
    let directory = agrees_with_flat(
        "parameter-fresh-twice",
        &[
            (
                "comp.ideal",
                "export enum Person = P1 | P2
export model Owners {
  var last: lone Person
  init { no last }
  export behavior b(p: Person, p_1: Person, a_p: Person) {
    guard { p != a_p, p_1 = a_p }
    update { last = p }
  }
  reachable Some { some last }
}\n",
            ),
            (
                "system.ideal",
                "model Sys {
  import { Person, Owners } from \"./comp.ideal\"
  var p: lone Person
  var p_1: lone Person
  init { no p, no p_1 }
  instance a = Owners
  scope steps = 2
}\n",
            ),
            (
                "flat.ideal",
                "model Sys {
  enum Person = P1 | P2
  var p: lone Person
  var spare: lone Person
  init { no p, no spare }
  var a_last: lone Person
  init { no a_last }
  behavior a_b(fresh: Person, p_1: Person, a_p: Person) {
    guard { fresh != a_p, p_1 = a_p }
    update { a_last = fresh }
  }
  reachable a_Some { some a_last }
  scope steps = 2
}\n",
            ),
        ],
    );
    // Every checker reaches `a_Some`; those that report a depth reach it in
    // one step (sat reports none).
    let rows = all_checkers(&directory.join("system.ideal"));
    let some: Vec<_> = rows
        .iter()
        .filter(|(question, ..)| question == "\"a_Some\"")
        .collect();
    assert_eq!(some.len(), 4, "{rows:?}");
    assert!(
        some.iter()
            .all(|(_, checker, verdict, _, depth)| verdict == "\"reachable\""
                && (depth == "1" || checker == "\"sat\"" && depth == "null")),
        "{rows:?}"
    );
    // A witness and a step witness name the three parameters as written.
    let system = directory.join("system.ideal");
    let system = system.to_str().unwrap();
    for arguments in [
        &["witness", system, "a_Some"][..],
        &["witness-step", system, "a_b", "some a_last"][..],
    ] {
        let (_, output, stderr) = run(arguments);
        let output: serde_json::Value =
            serde_json::from_str(&output).unwrap_or_else(|_| panic!("{arguments:?}: {stderr}"));
        let commands = output["trace"]["commands"].as_array().unwrap();
        assert_eq!(
            commands.last().unwrap(),
            &serde_json::json!({"kind": "a_b", "p": "P1", "p_1": "P2", "a_p": "P2"}),
            "{arguments:?}"
        );
    }
}

/// The IR's written names cannot make two parameters of one action one
/// command key; the source never writes such an IR.
#[test]
fn the_ir_refuses_written_names_that_merge_parameters() {
    let directory = counters("parameter-ir-alias", "0..4");
    let (code, ir, stderr) = run(&[
        "generate",
        directory.join("system.ideal").to_str().unwrap(),
        "ir",
    ]);
    assert_eq!(code, Some(0), "{stderr}");
    let mut ir: serde_json::Value = serde_json::from_str(&ir).unwrap();
    let bump = ir["actions"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|action| action["name"] == "a_bump")
        .unwrap();
    bump["params"]
        .as_array_mut()
        .unwrap()
        .push(serde_json::json!({"name": "other", "sort": "Request", "written": "r"}));
    let path = directory.join("alias.json");
    std::fs::write(&path, ir.to_string()).unwrap();
    let (code, _, stderr) = run(&[path.to_str().unwrap(), "--checker", "all"]);
    assert_eq!(code, Some(2), "{stderr}");
    assert!(
        stderr.contains("a_bump: parameters a_r and other are both written r"),
        "{stderr}"
    );

    // `kind` is the command key `$kind`, so it merges with `$kind` too.
    let params = ir["actions"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|action| action["name"] == "a_bump")
        .unwrap()["params"]
        .as_array_mut()
        .unwrap();
    params.pop();
    params[0]["written"] = serde_json::json!("kind");
    params.push(serde_json::json!({"name": "other", "sort": "Request", "written": "$kind"}));
    std::fs::write(&path, ir.to_string()).unwrap();
    let (code, _, stderr) = run(&[path.to_str().unwrap(), "--checker", "all"]);
    assert_eq!(code, Some(2), "{stderr}");
    assert!(
        stderr.contains("a_bump: parameters a_r and other are both written $kind"),
        "{stderr}"
    );
}

/// `#` before a binder or a named member is the same name to the parser,
/// so it is the same name when a component's binders are renamed.
#[test]
fn a_hash_binder_or_member_is_renamed_like_its_name() {
    agrees_with_flat(
        "parameter-hash",
        &[
            (
                "comp.ideal",
                "export enum Person = P1 | P2
export model Owners {
  var last: lone Person
  init { no last }
  export behavior b(H2: Person) { update { last = H2 } }
  reachable Some { some last }
  invariant Each { all #p: Person | p = p }
}\n",
            ),
            (
                "system.ideal",
                "model Sys {
  import { Person, Owners } from \"./comp.ideal\"
  entity Handler { #H1, H2 }
  var p: lone Person
  init { no p }
  instance a = Owners
  scope steps = 2
}\n",
            ),
            (
                "flat.ideal",
                "model Sys {
  enum Person = P1 | P2
  entity Handler { #H1, H2 }
  var p: lone Person
  init { no p }
  var a_last: lone Person
  init { no a_last }
  behavior a_b(a_H2: Person) { update { a_last = a_H2 } }
  reachable a_Some { some a_last }
  invariant a_Each { all #a_p: Person | a_p = a_p }
  scope steps = 2
}\n",
            ),
        ],
    );
}

/// The end of a range `lo..hi` is not right of a `.` join (review of #291):
/// a parameter named like a record field is renamed there, while `x.value`
/// stays ambiguous.
#[test]
fn a_range_end_is_not_a_field_access() {
    agrees_with_flat(
        "parameter-range",
        &[
            (
                "comp.ideal",
                "export data Amount = { value: Nat }
export model Counter {
  var n: one Nat
  init { n = 0 }
  export behavior set(value: Nat) {
    guard { n in 0..value }
    update { n = value }
  }
  reachable Two { n = 2 }
}\n",
            ),
            (
                "system.ideal",
                "model Sys {
  import { Amount, Counter } from \"./comp.ideal\"
  var value: one Nat
  init { value = 0 }
  instance a = Counter
  scope Int = 0..2, steps = 2
}\n",
            ),
            (
                "flat.ideal",
                "model Sys {
  data Amount = { value: Nat }
  var value: one Nat
  init { value = 0 }
  var a_n: one Nat
  init { a_n = 0 }
  behavior a_set(a_value: Nat) {
    guard { a_n in 0..a_value }
    update { a_n = a_value }
  }
  reachable a_Two { a_n = 2 }
  scope Int = 0..2, steps = 2
}\n",
            ),
        ],
    );
}

/// A renamed parameter named like a built-in function stays the function
/// where it is called (review of #291): `len(log)` is the length of `log`,
/// and only the bare `len` reads the parameter.
#[test]
fn a_call_of_a_built_in_is_not_a_read_of_a_renamed_parameter() {
    agrees_with_flat(
        "parameter-built-in",
        &[
            (
                "comp.ideal",
                "export enum Entry = A | B
export sequence Journal = Entry, max = 2
export model Log {
  var log: one Journal
  init { log = Journal[] }
  export behavior add(len: Entry) {
    guard { len(log) < 2 }
    update { log = append(log, len) }
  }
  invariant Bounded { len(log) <= 2 }
  reachable Full { len(log) = 2 }
}\n",
            ),
            (
                "system.ideal",
                "model Sys {
  import { Entry, Journal, Log } from \"./comp.ideal\"
  var len: one Nat
  init { len = 0 }
  instance a = Log
  scope Int = 0..2, steps = 3
}\n",
            ),
            (
                "flat.ideal",
                "model Sys {
  enum Entry = A | B
  sequence Journal = Entry, max = 2
  var len: one Nat
  init { len = 0 }
  var a_log: one Journal
  init { a_log = Journal[] }
  behavior a_add(a_len: Entry) {
    guard { len(a_log) < 2 }
    update { a_log = append(a_log, a_len) }
  }
  invariant a_Bounded { len(a_log) <= 2 }
  reachable a_Full { len(a_log) = 2 }
  scope Int = 0..2, steps = 3
}\n",
            ),
        ],
    );
}

/// A `#` name in a quantifier or `select` domain reads the renamed binder
/// as the plain name does (review of #291), and a binder's own domain still
/// reads the outer name.
#[test]
fn a_hash_name_in_a_binder_domain_reads_the_renamed_binder() {
    let directory = agrees_with_flat(
        "domain-hash",
        &[
            (
                "comp.ideal",
                "export enum Person = P1 | P2
export model Owners {
  var last: lone Person
  init { no last }
  export behavior b(p: Person) { update { last = p } }
  transition All on b { all q: #p | q = P1 }
  transition Select on b { some (select(q: #p | q = q) & P2) implies p = P1 }
  invariant Outer { all p: #last | p in last }
}\n",
            ),
            (
                "system.ideal",
                "model Sys {
  import { Person, Owners } from \"./comp.ideal\"
  rel p: one Person
  fact { p = P1 }
  instance a = Owners
  scope steps = 2
}\n",
            ),
            (
                "flat.ideal",
                "model Sys {
  enum Person = P1 | P2
  rel p: one Person
  fact { p = P1 }
  var a_last: lone Person
  init { no a_last }
  behavior a_b(a_p: Person) { update { a_last = a_p } }
  transition a_All on a_b { all q: #a_p | q = P1 }
  transition a_Select on a_b { some (select(q: #a_p | q = q) & P2) implies a_p = P1 }
  invariant a_Outer { all a_p: #a_last | a_p in a_last }
  scope steps = 2
}\n",
            ),
        ],
    );
    let rows = all_checkers(&directory.join("system.ideal"));
    for question in ["\"a_All\"", "\"a_Select\""] {
        assert!(
            rows.iter()
                .any(|(name, _, verdict, ..)| name == question && verdict == "\"violated\""),
            "{question}: {rows:?}"
        );
    }
}

/// The named members of an entity after its description are names of the
/// composition too.
#[test]
fn a_parameter_may_have_the_name_of_an_entity_member() {
    agrees_with_flat(
        "parameter-entity",
        &[
            (
                "comp.ideal",
                "export enum Person = P1 | P2
export model Owners {
  var last: lone Person
  init { no last }
  export behavior b(K2: Person) { update { last = K2 } }
  reachable Some { some last }
}\n",
            ),
            (
                "system.ideal",
                "model Sys {
  import { Person, Owners } from \"./comp.ideal\"
  entity Key \"A key.\" { K1, #K2 }
  instance a = Owners
  scope steps = 2
}\n",
            ),
            (
                "flat.ideal",
                "model Sys {
  enum Person = P1 | P2
  entity Key \"A key.\" { K1, #K2 }
  var a_last: lone Person
  init { no a_last }
  behavior a_b(a_K2: Person) { update { a_last = a_K2 } }
  reachable a_Some { some a_last }
  scope steps = 2
}\n",
            ),
        ],
    );
}

/// `eventually always(r: …)` names its property `always`, as the parser
/// reads it, so the IR keeps `r` as the written name of its parameter.
#[test]
fn a_property_named_always_keeps_its_written_parameter() {
    let directory = files(
        "parameter-always",
        &[
            (
                "comp.ideal",
                "export enum Request = R1 | R2
export model C {
  var seen: set Request
  init { no seen }
  export behavior add(q: Request) { update { seen = seen + q } }
  eventually always(r: Request) { r in seen }
}\n",
            ),
            (
                "system.ideal",
                "model Sys {
  import { Request, C } from \"./comp.ideal\"
  var r: one Nat
  init { r = 0 }
  instance a = C
  scope Int = 0..1, steps = 3
}\n",
            ),
        ],
    );
    let (code, ir, stderr) = run(&[
        "generate",
        directory.join("system.ideal").to_str().unwrap(),
        "ir",
    ]);
    assert_eq!(code, Some(0), "{stderr}");
    let ir: serde_json::Value = serde_json::from_str(&ir).unwrap();
    let always = ir["temporal"]
        .as_array()
        .unwrap()
        .iter()
        .find(|check| check["name"] == "a_always")
        .unwrap_or_else(|| panic!("{ir}"));
    assert_eq!(always["params"][0]["written"], "r", "{always}");
}

/// A comment in the composition's file that spells a flattened name does
/// not keep `explain` from naming the instance as written.
#[test]
fn a_comment_does_not_change_the_names_explain_writes() {
    let path = variants(&[
        (
            "storage.ideal",
            "guard { no request.receipt, head < 2 }",
            "guard { head < 9 }",
        ),
        (
            "system.ideal",
            "invariant HeadBounded",
            "// east_commit east_head\ninvariant HeadBounded",
        ),
    ]);
    let (_, stdout, stderr) = run(&["explain", &path]);
    assert!(
        stdout.contains("`east.commit(request = R1)` sets `eastReceipt`"),
        "{stdout}{stderr}"
    );
    assert!(!stdout.contains("east_"), "{stdout}");
}

/// A model of the root file that no instance uses is not part of the checked
/// model, so its names do not stop `explain` from writing instance names as
/// the composition does (review of #291).
#[test]
fn an_unused_model_does_not_change_the_names_explain_writes() {
    let path = variants(&[
        (
            "storage.ideal",
            "guard { no request.receipt, head < 2 }",
            "guard { head < 9 }",
        ),
        (
            "system.ideal",
            "invariant HeadBounded",
            "export model Other {\n  var east_head: one Nat\n  init { east_head = 0 }\n  behavior east_commit() { update { east_head = 0 } }\n}\ninvariant HeadBounded",
        ),
    ]);
    let (code, stdout, stderr) = run(&["explain", &path]);
    assert_eq!(code, Some(1), "{stdout}{stderr}");
    assert!(
        stdout.contains("`east.commit(request = R1)` sets `eastReceipt`"),
        "{stdout}{stderr}"
    );
    assert!(!stdout.contains("east_"), "{stdout}");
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
        message.contains("system.ideal:12:3: unknown state nosuch"),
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
        message.contains("system.ideal:9:3: unknown model Delivery"),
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
        message.contains("system.ideal:4:3: duplicate model Storage"),
        "{message}"
    );
}

#[rustfmt::skip]
#[path = "generated/counters.rs"]
mod counters_bindings;

/// An implementation of `fixtures/composition/counters`: each bump records
/// the counter before it, as the model does; `SKIP` makes `a.bump` forget
/// to count.
struct Counters<const SKIP: bool>(counters_bindings::State);

impl<const SKIP: bool> counters_bindings::Sys for Counters<SKIP> {
    fn new(_: &counters_bindings::Config) -> Self {
        Self(counters_bindings::State {
            r: 0,
            o: Default::default(),
            p: Default::default(),
            a_n: 0,
            b_n: 0,
        })
    }

    fn state(&self) -> counters_bindings::State {
        self.0.clone()
    }

    fn a_bump(&mut self, r: counters_bindings::Request) -> bool {
        if self.0.o.contains_key(&r) {
            return false;
        }
        self.0.o.insert(r, self.0.a_n);
        self.0.a_n += u64::from(!SKIP);
        true
    }

    fn b_bump(&mut self, r: counters_bindings::Request) -> bool {
        if self.0.p.contains_key(&r) {
            return false;
        }
        self.0.p.insert(r, self.0.b_n);
        self.0.b_n += 1;
        true
    }
}

/// The generated Rust conformance check of a composition takes commands
/// under the parameter's written name, and the generated file is the
/// current output of `generate … rust`.
#[test]
fn generated_rust_conformance_uses_written_parameter_names() {
    let system = root().join("fixtures/composition/counters/system.ideal");
    let (code, generated, stderr) = run(&["generate", system.to_str().unwrap(), "rust"]);
    assert_eq!(code, Some(0), "{stderr}");
    assert_eq!(
        generated,
        include_str!("generated/counters.rs"),
        "regenerate tests/generated/counters.rs"
    );
    let budget = idealis_check::conform::Budget::default();
    let report = counters_bindings::conformance::<Counters<false>>(budget);
    assert_eq!(
        report.status,
        idealis_check::conform::Status::Matched,
        "{report:?}"
    );
    assert!(report.transitions > 0, "{report:?}");
    let report = counters_bindings::conformance::<Counters<true>>(budget);
    assert_eq!(
        report.status,
        idealis_check::conform::Status::Mismatch,
        "{report:?}"
    );
    let failure = report.failure.unwrap();
    assert_eq!(
        failure.path.last(),
        Some(&serde_json::json!({"kind": "a_bump", "r": "R1"})),
        "{failure:?}"
    );
}

/// Every typed group of a quantifier binds its names: `q` in
/// `all p: Person, q: Person` is renamed like `p, q: Person` (review of
/// #291).
#[test]
fn every_typed_group_of_a_quantifier_is_renamed() {
    agrees_with_flat(
        "quantifier-groups",
        &[
            (
                "comp.ideal",
                "export enum Person = P1 | P2
export model Owners {
  var last: lone Person
  init { no last }
  export behavior b(x: Person) { update { last = x } }
  reachable Some { some last }
  invariant Typed { all p: Person, q: Person | q = q }
  invariant Shared { all p, q: Person | p = p or q = q }
}\n",
            ),
            (
                "system.ideal",
                "model Sys {
  import { Person, Owners } from \"./comp.ideal\"
  var q: lone Person
  init { no q }
  instance a = Owners
  scope steps = 2
}\n",
            ),
            (
                "flat.ideal",
                "model Sys {
  enum Person = P1 | P2
  var q: lone Person
  init { no q }
  var a_last: lone Person
  init { no a_last }
  behavior a_b(x: Person) { update { a_last = x } }
  reachable a_Some { some a_last }
  invariant a_Typed { all p: Person, a_q: Person | a_q = a_q }
  invariant a_Shared { all p, a_q: Person | p = p or a_q = a_q }
  scope steps = 2
}\n",
            ),
        ],
    );
}

/// A renamed binder binds wherever the parser binds it (review of #291): a
/// later quantifier domain reads an earlier binder of the same quantifier,
/// and a guard's `let` stays bound in the behavior's update.
#[test]
fn a_renamed_binder_reaches_later_domains_and_the_update() {
    agrees_with_flat(
        "binder-scope-reach",
        &[
            (
                "comp.ideal",
                "export enum Person = P1 | P2
export model Owners {
  var last: lone Person
  init { no last }
  export behavior b(q: Person) {
    guard {
      let p = P2
      p = q
    }
    update { last = p }
  }
  reachable Later { some p: Person, q: p | q = P2 }
  invariant Last { no last or last = P2 }
}\n",
            ),
            (
                "system.ideal",
                "model Sys {
  import { Person, Owners } from \"./comp.ideal\"
  rel p: one Person
  fact { p = P1 }
  instance a = Owners
  scope steps = 2
}\n",
            ),
            (
                "flat.ideal",
                "model Sys {
  enum Person = P1 | P2
  rel p: one Person
  fact { p = P1 }
  var a_last: lone Person
  init { no a_last }
  behavior a_b(q: Person) {
    guard {
      let a_p = P2
      a_p = q
    }
    update { a_last = a_p }
  }
  reachable a_Later { some a_p: Person, q: a_p | q = P2 }
  invariant a_Last { no a_last or a_last = P2 }
  scope steps = 2
}\n",
            ),
        ],
    );
}

/// The binder of `choose(x: S | P)` is renamed like the one of `select`
/// when a root name clashes with it (review of #291).
#[test]
fn a_choose_predicate_binder_is_renamed() {
    agrees_with_flat(
        "choose-binder",
        &[
            (
                "comp.ideal",
                "export enum Person = P1 | P2
export model Owners {
  var last: lone Person
  init { no last }
  export behavior b() { update { last = choose(p: Person | p = P2) } }
  reachable Chosen { last = P2 }
}\n",
            ),
            (
                "system.ideal",
                "model Sys {
  import { Person, Owners } from \"./comp.ideal\"
  rel p: one Person
  fact { p = P1 }
  instance a = Owners
  scope steps = 2
}\n",
            ),
            (
                "flat.ideal",
                "model Sys {
  enum Person = P1 | P2
  rel p: one Person
  fact { p = P1 }
  var a_last: lone Person
  init { no a_last }
  behavior a_b() { update { a_last = choose(a_p: Person | a_p = P2) } }
  reachable a_Chosen { a_last = P2 }
  scope steps = 2
}\n",
            ),
        ],
    );
}

/// `x.(p)` is a field access like `x.p` (review of #291): only the type of
/// `x` tells whether `p` is the field or the renamed parameter.
#[test]
fn a_parenthesized_join_operand_is_a_field_access() {
    let directory = files(
        "parenthesized-join",
        &[
            (
                "comp.ideal",
                "export data Amount = { value: Nat }
export model Counter {
  var n: one Nat
  init { n = 0 }
  export behavior b(row: Amount, value: Nat) {
    guard { row.(value) = value }
    update { n = value }
  }
  reachable Two { n = 2 }
}\n",
            ),
            (
                "system.ideal",
                "model Sys {
  import { Amount, Counter } from \"./comp.ideal\"
  var value: one Nat
  init { value = 0 }
  instance a = Counter
  scope Int = 0..2, steps = 2
}\n",
            ),
        ],
    );
    let message = error(directory.join("system.ideal").to_str().unwrap());
    assert!(
        message
            .contains("comp.ideal:6:18: value is both a record field and a name of a; rename one"),
        "{message}"
    );
}

/// A bare name in a quantifier domain that names a sort is the sort, even
/// where a renamed parameter of the same name is in scope (review of #291):
/// only the second `p` of `all q: p | q = p` reads the parameter.
#[test]
fn a_sort_in_a_domain_is_not_a_read_of_a_renamed_parameter() {
    let directory = agrees_with_flat(
        "domain-sort",
        &[
            (
                "comp.ideal",
                "export enum Person = P1 | P2
export model Owners {
  var last: lone Person
  init { no last }
  export behavior b(p: Person) { update { last = p } }
}\n",
            ),
            (
                "system.ideal",
                "model Sys {
  import { Person, Owners } from \"./comp.ideal\"
  type p = Person
  instance a = Owners
  transition Everyone on a.b { all q: p | q = p }
  transition Listed on a.b { some q: {p} | q = p }
  transition Wrapped on a.b { all q: (p) | q = p }
  transition Picked on a.b { choose(q: p) = p }
  scope steps = 2
}\n",
            ),
            (
                "flat.ideal",
                "model Sys {
  enum Person = P1 | P2
  type p = Person
  var a_last: lone Person
  init { no a_last }
  behavior a_b(a_p: Person) { update { a_last = a_p } }
  transition Everyone on a_b { all q: p | q = a_p }
  transition Listed on a_b { some q: {a_p} | q = a_p }
  transition Wrapped on a_b { all q: (p) | q = a_p }
  transition Picked on a_b { choose(q: a_p) = a_p }
  scope steps = 2
}\n",
            ),
        ],
    );
    let rows = all_checkers(&directory.join("system.ideal"));
    for (question, verdict) in [
        ("Everyone", "violated"),
        ("Listed", "holds"),
        ("Wrapped", "violated"),
        ("Picked", "holds"),
    ] {
        assert!(
            rows.iter()
                .any(|(asked, _, answer, ..)| asked == &format!("\"{question}\"")
                    && answer == &format!("\"{verdict}\"")),
            "{question}: {rows:?}"
        );
    }
}

/// A renamed binder does not take the internal name of a member shared by
/// several enums (review of #291): with `p` in enums `a` and `Other`, the
/// member of `a` is `a_p`, so the parameter `p` of instance `a` is `a_p_1`.
#[test]
fn a_renamed_binder_avoids_the_internal_name_of_a_shared_member() {
    agrees_with_flat(
        "shared-member",
        &[
            (
                "comp.ideal",
                "export enum Person = P1 | P2
export model Owners {
  var last: lone Person
  init { no last }
  export behavior b(p: Person) { update { last = p } }
  reachable Set { some last }
}\n",
            ),
            (
                "system.ideal",
                "model Sys {
  import { Person, Owners } from \"./comp.ideal\"
  enum a = p | Q1
  enum Other = p | Q2
  var mode: one a
  init { mode = p }
  instance a = Owners
  scope steps = 2
}\n",
            ),
            (
                "flat.ideal",
                "model Sys {
  enum Person = P1 | P2
  enum a = p | Q1
  enum Other = p | Q2
  var mode: one a
  init { mode = p }
  var a_last: lone Person
  init { no a_last }
  behavior a_b(a_p_1: Person) { update { a_last = a_p_1 } }
  reachable a_Set { some a_last }
  scope steps = 2
}\n",
            ),
        ],
    );
}

/// A binder written like the internal name of a shared enum member is
/// renamed (review of #291): with `Busy` in enums `State` and `Other`,
/// `State_Busy` names the member of `State`, which no source may write.
#[test]
fn a_binder_named_like_a_shared_member_internal_name_is_renamed() {
    agrees_with_flat(
        "shared-member-binder",
        &[
            (
                "comp.ideal",
                "export enum Person = P1 | P2
export model Owners {
  var last: lone Person
  init { no last }
  export behavior b(State_Busy: Person) { update { last = State_Busy } }
  reachable Set { some last }
}\n",
            ),
            (
                "system.ideal",
                "model Sys {
  import { Person, Owners } from \"./comp.ideal\"
  enum State = Busy | Idle
  enum Other = Busy | Off
  var mode: one State
  init { mode = Busy }
  instance a = Owners
  scope steps = 2
}\n",
            ),
            (
                "flat.ideal",
                "model Sys {
  enum Person = P1 | P2
  enum State = Busy | Idle
  enum Other = Busy | Off
  var mode: one State
  init { mode = Busy }
  var a_last: lone Person
  init { no a_last }
  behavior a_b(a_State_Busy: Person) { update { a_last = a_State_Busy } }
  reachable a_Set { some a_last }
  scope steps = 2
}\n",
            ),
        ],
    );
}
