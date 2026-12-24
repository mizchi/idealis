use ralloy::{Model, Severity};

const MODEL: &str = "
sig Node { succ: lone Node }
one sig Switch {}
abstract sig Color {}
one sig Red, Green extends Color {}
sig Orphan { dangling: set Node }
sig Counter { value: one Node, mirror: one Node } { mirror = value }
sig Mode {}
fact ModeExists { some Mode }
pred enabled { some Switch }
fun reds: set Color { Red }
pred painted[n: Node] { some n.succ and some reds }
assert Vacuous { not enabled implies some Node }
assert FactVacuous { no Mode implies some Node }
assert Fine { no succ implies (all n: Node | no n.succ) }
assert NeverChecked { some Node or no Node }
check Vacuous for 2 but 0 Int
check FactVacuous for 2 but 0 Int
inline: check { not enabled implies no Node } for 2 but 0 Int
check Fine for 2 but 0 Int
run painted for 2 but 0 Int
run { some Counter } for 2 but 0 Int
";

fn names<T>(items: &[T], name: impl Fn(&T) -> &str) -> Vec<String> {
    let mut out: Vec<String> = items.iter().map(|item| name(item).to_owned()).collect();
    out.sort();
    out
}

#[test]
fn outline_lists_declarations_with_their_references() {
    let outline = Model::parse(MODEL).unwrap().outline();
    let red = outline.signatures.iter().find(|s| s.name == "Red").unwrap();
    assert_eq!(red.multiplicity, "one");
    assert_eq!(
        red.parent
            .as_ref()
            .map(|p| (p.relation.as_str(), p.name.as_str())),
        Some(("extends", "Color"))
    );
    assert!(
        outline
            .signatures
            .iter()
            .find(|s| s.name == "Color")
            .unwrap()
            .abstract_
    );

    let painted = outline
        .predicates
        .iter()
        .find(|p| p.name == "painted")
        .unwrap();
    assert!(!painted.function);
    // The parameter `n` is bound, so only the signature in its domain, the
    // field and the called fun are references.
    assert_eq!(painted.references.signatures, ["Node"]);
    assert_eq!(painted.references.fields, ["succ"]);
    assert_eq!(painted.references.predicates, ["reds"]);
    assert!(
        outline
            .predicates
            .iter()
            .find(|p| p.name == "reds")
            .unwrap()
            .function
    );

    let vacuous = outline
        .assertions
        .iter()
        .find(|a| a.name == "Vacuous")
        .unwrap();
    assert!(vacuous.premise);
    assert_eq!(vacuous.references.predicates, ["enabled"]);
    assert!(
        !outline
            .assertions
            .iter()
            .find(|a| a.name == "NeverChecked")
            .unwrap()
            .premise
    );

    // Signature facts are facts; their implicit `this` is not a reference.
    assert!(
        outline
            .facts
            .iter()
            .any(|f| f.fields == ["mirror", "value"])
    );
}

#[test]
fn outline_names_the_target_of_commands_by_name() {
    let outline = Model::parse(MODEL).unwrap().outline();
    let targets: Vec<(String, Option<String>)> = outline
        .commands
        .iter()
        .map(|c| (c.label.clone(), c.target.clone()))
        .collect();
    assert_eq!(
        targets,
        [
            ("command-0".into(), Some("Vacuous".into())),
            ("command-1".into(), Some("FactVacuous".into())),
            ("inline".into(), None),
            ("command-3".into(), Some("Fine".into())),
            ("command-4".into(), Some("painted".into())),
            ("command-5".into(), None),
        ]
    );
    assert_eq!(outline.commands[5].references.signatures, ["Counter"]);
}

#[test]
fn lint_reports_vacuous_premises_from_multiplicity_and_from_facts() {
    let lint = Model::parse(MODEL).unwrap().lint(2_000_000).unwrap();
    let mut vacuous: Vec<&str> = lint
        .findings
        .iter()
        .filter(|f| f.rule == "vacuous-premise")
        .map(|f| f.subject.as_str())
        .collect();
    vacuous.sort();
    // `check Fine` has a satisfiable premise and is not reported.
    assert_eq!(vacuous, ["command-0", "command-1", "inline"]);
    assert!(
        lint.findings
            .iter()
            .filter(|f| f.rule == "vacuous-premise")
            .all(|f| f.severity == Severity::Suspect)
    );
}

#[test]
fn lint_reports_unused_declarations() {
    let lint = Model::parse(MODEL).unwrap().lint(2_000_000).unwrap();
    let subjects = |rule: &str| {
        let mut out: Vec<&str> = lint
            .findings
            .iter()
            .filter(|f| f.rule == rule)
            .map(|f| f.subject.as_str())
            .collect();
        out.sort();
        out
    };
    assert_eq!(subjects("unchecked-assertion"), ["NeverChecked"]);
    // Red and Green are atoms of the used Color; Counter's fields are used
    // in its signature fact.
    assert_eq!(subjects("unreferenced-signature"), ["Orphan"]);
    assert_eq!(subjects("unreferenced-field"), ["dangling"]);
}

#[test]
fn lint_does_not_count_an_exhausted_budget_as_a_satisfiable_premise() {
    let lint = Model::parse(MODEL).unwrap().lint(1).unwrap();
    let premises: Vec<_> = lint
        .findings
        .iter()
        .filter(|f| f.rule == "vacuous-premise" || f.rule == "premise-unknown")
        .collect();
    // Four checks have a premise; none may disappear for lack of budget.
    assert_eq!(premises.len(), 4);
    assert!(
        premises
            .iter()
            .filter(|f| f.rule == "premise-unknown")
            .all(|f| f.severity == Severity::Unknown)
    );
}

#[test]
fn outline_and_lint_are_available_over_the_json_protocol() {
    let mut engine = ralloy::Engine;
    let source = serde_json::to_string(MODEL).unwrap();
    let outline = engine.dispatch(
        format!(r#"{{"version":1,"request":{{"kind":"outline","source":{source}}}}}"#).as_bytes(),
    );
    assert_eq!(outline["kind"], "outline");
    assert_eq!(outline["result"]["commands"][4]["target"], "painted");
    let lint = engine.dispatch(
        format!(
            r#"{{"version":1,"request":{{"kind":"lint","source":{source},"maxWork":2000000}}}}"#
        )
        .as_bytes(),
    );
    assert_eq!(lint["kind"], "lint");
    assert!(
        lint["result"]["findings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f["rule"] == "vacuous-premise" && f["severity"] == "suspect")
    );
}

#[test]
fn outline_keeps_names_without_inventing_them() {
    let outline = Model::parse(MODEL).unwrap().outline();
    assert_eq!(
        names(&outline.signatures, |s| &s.name),
        [
            "Color", "Counter", "Green", "Mode", "Node", "Orphan", "Red", "Switch"
        ]
    );
    assert_eq!(
        names(&outline.fields, |f| &f.name),
        ["dangling", "mirror", "succ", "value"]
    );
}

/// A concrete model: one `one sig` per item, more than analysis takes.
fn inventory(items: usize, command: &str) -> String {
    let mut source = String::from("abstract sig Item { next: lone Item }\n");
    for index in 0..items {
        source.push_str(&format!("one sig I{index} extends Item {{}}\n"));
    }
    source.push_str("pred linked { some next }\n");
    source.push_str(command);
    source
}

#[test]
fn the_outline_reads_models_beyond_the_analysis_limits() {
    let source = inventory(40, "run linked for 12 but 0 Int\n");
    assert!(Model::parse(&source).is_err());
    let outline = Model::read_outline(&source, &Default::default()).unwrap();
    assert_eq!(outline.signatures.len(), 41);
    assert_eq!(outline.commands.len(), 1);
    assert_eq!(outline.commands[0].references.predicates, vec!["linked"]);
}

#[test]
fn the_outline_reads_a_module_without_commands() {
    let source = inventory(3, "");
    assert!(Model::parse(&source).is_err());
    let outline = Model::read_outline(&source, &Default::default()).unwrap();
    assert_eq!(outline.signatures.len(), 4);
    assert!(outline.commands.is_empty());
    assert_eq!(outline.predicates.len(), 1);
}

#[test]
fn the_outline_keeps_a_bound_on_declarations() {
    let error = Model::read_outline(&inventory(5000, ""), &Default::default())
        .err()
        .unwrap();
    assert_eq!(error.kind, ralloy::ErrorKind::Resource, "{}", error.message);
}

#[test]
fn the_outline_request_reads_models_beyond_the_analysis_limits() {
    let request = serde_json::json!({
        "version": 1,
        "request": {"kind": "outline", "source": inventory(40, "run linked for 12 but 0 Int\n")},
    });
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ralloy"))
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    std::io::Write::write_all(
        child.stdin.as_mut().unwrap(),
        format!("{request}\n").as_bytes(),
    )
    .unwrap();
    drop(child.stdin.take());
    let output = child.wait_with_output().unwrap();
    let response: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(response["kind"], "outline", "{response}");
    assert_eq!(
        response["result"]["signatures"].as_array().unwrap().len(),
        41
    );
}

/// `sig S in A + B` is outlined with every parent; analysis still refuses it.
#[test]
fn the_outline_lists_every_parent_of_a_subset_signature() {
    let source = "sig A {} sig B {} sig C {} sig S, T in A + B + C {} run {} for 2";
    let error = Model::parse(source).err().unwrap();
    assert_eq!(
        error.kind,
        ralloy::ErrorKind::Unsupported,
        "{}",
        error.message
    );
    let outline = Model::read_outline(source, &Default::default()).unwrap();
    for name in ["S", "T"] {
        let parent = outline
            .signatures
            .iter()
            .find(|s| s.name == name)
            .unwrap()
            .parent
            .as_ref()
            .unwrap();
        assert_eq!(parent.relation, "in");
        assert_eq!(parent.name, "A");
        assert_eq!(parent.others, vec!["B", "C"]);
    }
    let single = outline.signatures.iter().find(|s| s.name == "A").unwrap();
    assert!(single.parent.is_none());
}

/// A signature fact is taken for `pred/totalOrder` only when it names the
/// two fields it orders (plan 0183): reading a `one sig` with 1023 fields
/// does not try each of its pairs of fields as an order.
#[test]
fn the_outline_does_not_try_every_pair_of_fields_as_an_order() {
    let fields: Vec<String> = (0..512)
        .map(|i| format!("a{i}: E"))
        .chain((0..511).map(|i| format!("b{i}: E -> E")))
        .collect();
    let every = (0..512)
        .map(|i| format!("a{i}"))
        .collect::<Vec<_>>()
        .join(" + ");
    for fact in ["some a0".to_owned(), format!("some {every}")] {
        let source = format!(
            "sig E {{}} one sig S {{ {} }} {{ {fact} }} run {{}} for 2",
            fields.join(", ")
        );
        let (sender, receiver) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let outline = Model::read_outline(&source, &Default::default()).unwrap();
            sender.send(outline.signatures.len()).unwrap();
        });
        let signatures = receiver
            .recv_timeout(std::time::Duration::from_secs(10))
            .expect("the outline tried the pairs of fields");
        assert_eq!(signatures, 2);
    }
}
