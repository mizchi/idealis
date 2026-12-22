// Set literals `{a, b}` and quantifiers bounded by a set expression (#242).
use std::path::{Path, PathBuf};
use std::process::Command;

fn write(name: &str, source: &str) -> PathBuf {
    let directory =
        std::env::temp_dir().join(format!("set-literals-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let path = directory.join("model.ideal");
    std::fs::write(&path, source).unwrap();
    path
}

fn run(args: &[&str]) -> (Option<i32>, String, String) {
    let output = Command::new(env!("CARGO_BIN_EXE_idealis-check"))
        .args(args)
        .output()
        .unwrap();
    (
        output.status.code(),
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}

/// Every checker's verdict on one question (in one config, when given);
/// unsupported answers carry their reason. A negative conclusion from an
/// exhaustive checker carries its coverage unless that is `complete`, so
/// a bounded `holds` or `unreachable` does not pass for a proof; SAT's
/// bounded answers and bounded witnesses keep their bare verdict.
fn answers(stdout: &str, config: Option<&str>, question: &str) -> Vec<(String, String)> {
    let report: serde_json::Value = serde_json::from_str(stdout).unwrap();
    let entry = report
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| {
            entry["question"] == question && config.is_none_or(|config| entry["config"] == config)
        })
        .unwrap_or_else(|| panic!("no {question} in {stdout}"));
    let mut out: Vec<(String, String)> = entry["answers"]
        .as_array()
        .unwrap()
        .iter()
        .map(|answer| {
            let checker = answer["checker"].as_str().unwrap().to_owned();
            let verdict = answer["verdict"].as_str().unwrap();
            let coverage = answer["coverage"]["kind"].as_str().unwrap_or("missing");
            let exhaustive = matches!(checker.as_str(), "reference" | "explicit" | "rprob");
            let negative = matches!(verdict, "holds" | "unreachable");
            let verdict = if exhaustive && negative && coverage != "complete" {
                format!("{verdict} ({coverage})")
            } else {
                verdict.to_owned()
            };
            (checker, verdict)
        })
        .collect();
    out.extend(
        entry["unsupported"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|answer| {
                (
                    answer["checker"].as_str().unwrap().to_owned(),
                    format!("unsupported: {}", answer["reason"].as_str().unwrap()),
                )
            }),
    );
    out.sort();
    out
}

/// Runs every checker; each listed checker gives each question its
/// expected verdict, and no other checker disagrees.
fn assert_verdicts(
    path: &Path,
    config: Option<&str>,
    checkers: &[&str],
    expected: &[(&str, &str)],
) -> String {
    let (code, stdout, stderr) = run(&[path.to_str().unwrap(), "--checker", "all"]);
    assert_eq!(code, Some(0), "{stderr}\n{stdout}");
    for (question, verdict) in expected {
        let answers = answers(&stdout, config, question);
        for checker in checkers {
            assert!(
                answers.contains(&((*checker).to_owned(), (*verdict).to_owned())),
                "{question}: {checker} should be {verdict}: {answers:?}"
            );
        }
        for (checker, answer) in &answers {
            assert!(
                answer == verdict || answer.starts_with("unsupported: "),
                "{question}: {checker} answered {answer}, not {verdict}"
            );
        }
    }
    stdout
}

#[test]
fn a_bounded_negative_conclusion_is_not_an_exhaustive_verdict() {
    let report = |checker: &str, verdict: &str, coverage: &str| {
        serde_json::json!([{
            "question": "Q",
            "answers": [{
                "question": "Q",
                "checker": checker,
                "verdict": verdict,
                "coverage": { "kind": coverage },
            }],
        }])
        .to_string()
    };
    for checker in ["reference", "explicit", "rprob"] {
        for verdict in ["holds", "unreachable"] {
            assert_eq!(
                answers(&report(checker, verdict, "bounded"), None, "Q"),
                [(checker.to_owned(), format!("{verdict} (bounded)"))]
            );
            assert_eq!(
                answers(&report(checker, verdict, "complete"), None, "Q"),
                [(checker.to_owned(), verdict.to_owned())]
            );
        }
        assert_eq!(
            answers(&report(checker, "reachable", "bounded"), None, "Q"),
            [(checker.to_owned(), "reachable".to_owned())]
        );
    }
    assert_eq!(
        answers(&report("sat", "holds", "bounded"), None, "Q"),
        [("sat".to_owned(), "holds".to_owned())]
    );
}

fn parse_error(path: &Path) -> String {
    let (code, stdout, stderr) = run(&[path.to_str().unwrap()]);
    assert_eq!(code, Some(2), "{stdout}{stderr}");
    stderr
}

const VALUES: &str = "model Values {\n\
     rel values: set Nat\n\
     var picked: lone Nat\n\
     init { no picked }\n\
     behavior pick(n: Nat) { guard { n in values and no picked } update { picked = n } }\n\
     invariant InValues { no picked or picked in values }\n\
     reachable PickedTwo { picked = 2 }\n\
     reachable PickedThree expect unreachable { picked = 3 }\n";

#[test]
fn a_config_pin_with_a_set_literal_is_a_fixed_value() {
    let path = write(
        "config-pin",
        &format!("{VALUES}config small {{ values = {{1, 2}}, scope Int = 0..3 }}\n}}\n"),
    );
    assert_verdicts(
        &path,
        Some("small"),
        &["reference", "explicit", "rprob"],
        &[
            ("InValues", "holds"),
            ("PickedTwo", "reachable"),
            ("PickedThree", "unreachable"),
        ],
    );
}

#[test]
fn a_set_literal_in_a_fact_matches_union() {
    for (name, values) in [("literal", "{1, 2,}"), ("union", "union(1, 2)")] {
        let path = write(
            &format!("fact-{name}"),
            &format!(
                "{VALUES}fact {{ values = {values} }}\nscope Int = 0..3\n\
                 reachable Both {{ values = {{2, 1}} and {{1}} in values }}\n}}\n"
            ),
        );
        assert_verdicts(
            &path,
            None,
            &["reference", "explicit", "rprob"],
            &[
                ("InValues", "holds"),
                ("PickedTwo", "reachable"),
                ("PickedThree", "unreachable"),
                ("Both", "reachable"),
            ],
        );
    }
}

#[test]
fn set_literals_of_atoms_in_init_guards_updates_and_properties() {
    let path = write(
        "atoms",
        "model Lit {\n\
         enum Color = Red | Green | Blue\n\
         var seen: set Color\n\
         init { seen = {} }\n\
         behavior see(c: Color) { guard { c in {Red, Green} } update { seen = seen + {c} } }\n\
         behavior reset() { guard { seen = {Red, Green} } update { seen = {} } }\n\
         invariant NoBlue { Blue not in seen }\n\
         invariant Within { seen in {Red, Green} }\n\
         reachable Both { {Green, Red} = seen }\n\
         reachable AllThree expect unreachable { seen = {Red, Green, Blue} }\n}\n",
    );
    let stdout = assert_verdicts(
        &path,
        None,
        &["reference", "explicit", "rprob", "sat"],
        &[
            ("NoBlue", "holds"),
            ("Within", "holds"),
            ("Both", "reachable"),
        ],
    );
    let answers = answers(&stdout, None, "AllThree");
    for checker in ["reference", "explicit", "rprob"] {
        assert!(
            answers.contains(&(checker.into(), "unreachable".into())),
            "{answers:?}"
        );
    }
}

#[test]
fn set_literals_of_variants_and_records() {
    let path = write(
        "values",
        "model Keys {\n\
         variant Key = Plain | Imp(Nat)\n\
         data Pair = { a: Nat, b: Nat }\n\
         var keys: set Key\n\
         var pairs: set Pair\n\
         init { keys = {Plain(), Imp(1)} and pairs = {Pair { a: 0, b: 1 }} }\n\
         behavior add(n: Nat) { update { keys = keys + {Imp(n)} } }\n\
         invariant HasPlain { Plain() in keys }\n\
         reachable Two { {Imp(1), Imp(2)} in keys }\n\
         invariant OnePair { pairs = {Pair { a: 0, b: 1 }, Pair { a: 0, b: 1 }} }\n\
         scope Int = 0..2\n}\n",
    );
    assert_verdicts(
        &path,
        None,
        &["reference", "explicit", "rprob"],
        &[
            ("HasPlain", "holds"),
            ("Two", "reachable"),
            ("OnePair", "holds"),
        ],
    );
}

#[test]
fn shared_members_in_a_set_literal_take_the_expected_enum() {
    let path = write(
        "shared",
        "model E {\n\
         enum Parent = Waiting | Done\n\
         enum Child = Running | Done\n\
         var p: set Parent\n\
         init { p = {Waiting, Done} }\n\
         invariant Both { p = {Done, Waiting} }\n}\n",
    );
    assert_verdicts(
        &path,
        None,
        &["reference", "explicit"],
        &[("Both", "holds")],
    );
}

#[test]
fn a_set_literal_lists_single_values_of_one_sort() {
    let path = write(
        "set-element",
        "model E {\n\
         entity S\n\
         var a: set S\n\
         var b: set S\n\
         init { no a and no b }\n\
         invariant Bad { {a, b} = a }\n\
         scope S = 2\n}\n",
    );
    let message = parse_error(&path);
    assert!(message.contains("set literal"), "{message}");
    assert!(message.contains("one value"), "{message}");
    let path = write(
        "mixed-sorts",
        "model E {\n\
         enum Color = Red | Green\n\
         var n: one Nat\n\
         init { n = 0 }\n\
         invariant Bad { n in {1, Red} }\n\
         scope Int = 0..2\n}\n",
    );
    let message = parse_error(&path);
    assert!(message.contains("set literal"), "{message}");
}

#[test]
fn a_set_literal_survives_the_ir() {
    let path = write(
        "ir",
        &format!("{VALUES}fact {{ values = {{1, 2}} }}\nscope Int = 0..3\n}}\n"),
    );
    let (code, ir, stderr) = run(&["generate", path.to_str().unwrap(), "ir"]);
    assert_eq!(code, Some(0), "{stderr}");
    let json = path.with_extension("json");
    std::fs::write(&json, ir).unwrap();
    let (code, stdout, stderr) = run(&[json.to_str().unwrap(), "--checker", "all"]);
    // The IR keeps no `expect`, so properties expected otherwise exit 1.
    assert!(matches!(code, Some(0 | 1)), "{stderr}");
    assert!(
        answers(&stdout, None, "PickedThree").contains(&("explicit".into(), "unreachable".into()))
    );
    assert!(
        answers(&stdout, None, "PickedTwo").contains(&("reference".into(), "reachable".into()))
    );
}

// Quantifiers, select and sum bounded by a set expression.

const READS: &str = "model QuantifyValueSet {\n\
     data Snapshot = { a: Nat, b: Nat }\n\
     var reads: set Snapshot\n\
     init { no reads }\n\
     behavior read() { update { reads = reads + Snapshot { a: 1, b: 2 } } }\n\
     behavior even() { update { reads = reads + Snapshot { a: 2, b: 2 } } }\n\
     invariant NoTornRead expect violated { all r: reads | r.a = r.b }\n\
     invariant FieldWorkaround expect violated { all a, b: Nat | Snapshot { a: a, b: b } in reads implies a = b }\n\
     reachable Even { some r: reads | r.a = 2 and r.b = 2 }\n\
     reachable OneTorn { #select(r: reads | r.a < r.b) = 1 }\n\
     reachable TwoTorn expect unreachable { #select(r: reads | r.a < r.b) = 2 }\n\
     reachable Total { sum(r: reads | r.a) = 3 }\n\
     invariant Small { sum(r: reads | r.b) <= 4 }\n\
     reachable EqualTermsAllCount { sum(r: reads | r.b) = 4 }\n\
     scope Int = 0..2\n}\n";

#[test]
fn quantifiers_select_and_sum_range_over_a_set_of_records() {
    let path = write("reads", READS);
    let expected = [
        ("NoTornRead", "violated"),
        ("FieldWorkaround", "violated"),
        ("Even", "reachable"),
        ("OneTorn", "reachable"),
        ("TwoTorn", "unreachable"),
        ("Total", "reachable"),
        ("Small", "holds"),
        ("EqualTermsAllCount", "reachable"),
    ];
    let stdout = assert_verdicts(&path, None, &["reference", "explicit"], &expected);
    for (question, verdict) in expected {
        let answers = answers(&stdout, None, question);
        assert!(
            answers.contains(&("rprob".into(), verdict.into())),
            "{question}: {answers:?}"
        );
    }
}

#[test]
fn quantifiers_range_over_sets_of_atoms_and_literals() {
    let path = write(
        "atom-domains",
        "model Lit {\n\
         enum Color = Red | Green | Blue\n\
         var seen: set Color\n\
         init { no seen }\n\
         behavior see(c: Color) { guard { c != Blue } update { seen = seen + c } }\n\
         invariant NoBlue { all c: seen | c != Blue }\n\
         invariant NoBlueSelected { no select(c: seen | c = Blue) }\n\
         reachable SomeGreen { some c: seen, d: {Red, Green} - c | c = Green and d = Red }\n\
         reachable AllWarm expect unreachable { some seen and (all c: seen | c = Blue) }\n\
         invariant Literals { all n: {1, 2} | n > 0 }\n\
         scope Int = 0..2\n}\n",
    );
    assert_verdicts(
        &path,
        None,
        &["reference", "explicit", "rprob"],
        &[
            ("NoBlue", "holds"),
            ("NoBlueSelected", "holds"),
            ("SomeGreen", "reachable"),
            ("AllWarm", "unreachable"),
            ("Literals", "holds"),
        ],
    );
}

#[test]
fn every_checker_answers_a_quantifier_over_a_set_of_atoms() {
    let path = write(
        "atom-domains-sat",
        "model Lit {\n\
         enum Color = Red | Green | Blue\n\
         var seen: set Color\n\
         init { no seen }\n\
         behavior see(c: Color) { guard { c != Blue } update { seen = seen + c } }\n\
         invariant NoBlue { all c: seen | c != Blue }\n\
         reachable Two { some c: seen, d: seen - c | c in {Red, Green} and d in {Red, Green} }\n}\n",
    );
    let stdout = assert_verdicts(
        &path,
        None,
        &["reference", "explicit", "rprob", "sat"],
        &[("NoBlue", "holds")],
    );
    let answers = answers(&stdout, None, "Two");
    for checker in ["reference", "explicit", "rprob", "sat"] {
        assert!(
            answers.contains(&(checker.into(), "reachable".into())),
            "{answers:?}"
        );
    }
}

#[test]
fn a_bounded_quantifier_survives_the_ir() {
    let path = write("reads-ir", READS);
    let (code, ir, stderr) = run(&["generate", path.to_str().unwrap(), "ir"]);
    assert_eq!(code, Some(0), "{stderr}");
    assert!(ir.contains("\"domain\""), "{ir}");
    let json = path.with_extension("json");
    std::fs::write(&json, ir).unwrap();
    let (code, stdout, stderr) = run(&[json.to_str().unwrap(), "--checker", "all"]);
    // The IR keeps no `expect`, so properties expected otherwise exit 1.
    assert!(matches!(code, Some(0 | 1)), "{stderr}");
    assert!(answers(&stdout, None, "NoTornRead").contains(&("explicit".into(), "violated".into())));
    assert!(answers(&stdout, None, "OneTorn").contains(&("reference".into(), "reachable".into())));
    assert!(
        answers(&stdout, None, "TwoTorn").contains(&("reference".into(), "unreachable".into()))
    );
}

#[test]
fn a_quantifier_over_a_value_sort_points_to_a_set_expression() {
    let path = write(
        "value-sort",
        &READS.replace("all r: reads | r.a = r.b", "all r: Snapshot | r.a = r.b"),
    );
    let message = parse_error(&path);
    assert!(
        message.contains("only atoms and records of atoms are quantified"),
        "{message}"
    );
    assert!(message.contains("all r: reads"), "{message}");
}

#[test]
fn a_bounded_variable_is_not_in_scope_in_its_own_domain() {
    let path = write(
        "own-domain",
        "model Own {\n\
         entity S\n\
         rel next: S -> set S\n\
         var x: one Bool\n\
         init { x = false }\n\
         invariant Bad { all s: s.next | s = s }\n\
         scope S = 2\n}\n",
    );
    let message = parse_error(&path);
    assert!(message.contains("unknown name s"), "{message}");
}

#[test]
fn an_empty_domain_needs_a_sort() {
    let path = write(
        "empty-domain",
        "model Empty {\n\
         enum Color = Red | Blue\n\
         var x: one Color\n\
         init { x = Red }\n\
         invariant Bad { all c: {} | c = Blue }\n}\n",
    );
    let message = parse_error(&path);
    assert!(message.contains("no known sort"), "{message}");
}

#[test]
fn an_integer_domain_beyond_the_scope_is_not_truncated() {
    let path = write(
        "integer-domain-beyond-scope",
        "model Beyond {\n\
         var x: one Nat\n\
         init { x = 0 }\n\
         invariant AllBeyond expect violated { all n: {3} | n < 3 }\n\
         reachable SomeBeyond { some n: {3} | n = 3 }\n\
         reachable SelectBeyond { #select(n: {3} | n = 3) = 1 }\n\
         reachable SumBeyond { sum(n: {1, 3} | n) = 4 }\n\
         scope Int = 0..2\n}\n",
    );
    let stdout = assert_verdicts(
        &path,
        None,
        &["reference", "explicit"],
        &[
            ("AllBeyond", "violated"),
            ("SomeBeyond", "reachable"),
            ("SelectBeyond", "reachable"),
            ("SumBeyond", "reachable"),
        ],
    );
    for question in ["AllBeyond", "SomeBeyond", "SelectBeyond", "SumBeyond"] {
        let answers = answers(&stdout, None, question);
        assert!(
            answers.contains(&(
                "rprob".into(),
                "unsupported: the domain of n may hold integers outside the integer scope".into()
            )),
            "{question}: {answers:?}"
        );
    }
    // Each binder alone is refused, so none can be answered by truncation.
    for formula in [
        "all n: {3} | n < 3",
        "some n: {3} | n = 3",
        "#select(n: {3} | n = 3) = 1",
        "sum(n: {1, 3} | n) = 4",
    ] {
        let path = write(
            "integer-domain-beyond-scope-one",
            &format!(
                "model Beyond {{\nvar x: one Nat\ninit {{ x = 0 }}\n\
                 reachable Q {{ {formula} }}\nscope Int = 0..2\n}}\n"
            ),
        );
        let (_, stdout, stderr) = run(&[path.to_str().unwrap(), "--checker", "rprob"]);
        assert!(
            stdout.contains("outside the integer scope")
                || stderr.contains("outside the integer scope"),
            "{formula}: {stdout}{stderr}"
        );
    }
}

#[test]
fn an_integer_domain_within_the_scope_is_enumerated() {
    let path = write(
        "integer-domain-within-scope",
        "model Within {\n\
         var x: one Nat\n\
         init { x = 0 }\n\
         invariant AllWithin { all n: {2} | n < 3 }\n\
         reachable SomeWithin { some n: {2} | n = 2 }\n\
         reachable SelectWithin { #select(n: {1, 2} | n > 0) = 2 }\n\
         reachable SumWithin { sum(n: {1, 2} | n) = 3 }\n\
         scope Int = 0..2\n}\n",
    );
    assert_verdicts(
        &path,
        None,
        &["reference", "explicit", "rprob"],
        &[
            ("AllWithin", "holds"),
            ("SomeWithin", "reachable"),
            ("SelectWithin", "reachable"),
            ("SumWithin", "reachable"),
        ],
    );
}

#[test]
fn a_conditional_in_a_set_literal_keeps_its_branch_coverage() {
    let cond = "if { no v } then Red else Green";
    for literal in [
        format!("{{{cond}}}"),
        format!("{{Blue, {cond}}}"),
        format!("{{{cond}, Blue}}"),
        format!("{{{cond}, Blue, Green}}"),
        format!("{{Blue, {cond}, Green}}"),
        format!("{{Blue, Green, {cond}}}"),
        format!("{{{cond}, Blue, if {{ no v }} then Green else Blue}}"),
        format!("{{Blue, Green, Red, {cond}}}"),
    ] {
        let path = write(
            "branch-coverage",
            &format!(
                "model C {{\n\
                 enum Color = Red | Green | Blue\n\
                 var v: set Color\n\
                 init {{ no v }}\n\
                 behavior step() {{ update {{ v = {literal} }} }}\n}}\n"
            ),
        );
        let (code, stdout, stderr) = run(&["coverage", path.to_str().unwrap()]);
        assert_eq!(code, Some(0), "{literal}: {stderr}{stdout}");
        let report: serde_json::Value = serde_json::from_str(&stdout).unwrap();
        assert_eq!(report["branchCoverage"], "complete", "{literal}: {stdout}");
        let branches = report["actions"][0]["branches"].as_array().unwrap();
        let expected = literal.matches("if {").count();
        assert_eq!(branches.len(), expected, "{literal}: {stdout}");
        for branch in branches {
            for arm in ["then", "else"] {
                assert_eq!(branch[arm]["verdict"], "reachable", "{literal}: {stdout}");
            }
        }
    }
}

#[test]
fn a_bound_conditional_in_a_set_literal_keeps_its_branch_coverage() {
    let cond = "if { no v } then Red else Green";
    for (binding, value) in [
        (format!("c = {cond}"), "{c}"),
        (format!("c = {cond}"), "{Blue, c}"),
        (format!("c = {cond}"), "{c, Blue, Green}"),
        (format!("c = {cond}"), "{Blue, c, Green}"),
        (format!("c = {cond}"), "{Blue, Green, c}"),
        (format!("c = {{{cond}}}"), "c"),
        (format!("c = {{Blue, {cond}, Green}}"), "c"),
    ] {
        let path = write(
            "bound-branch-coverage",
            &format!(
                "model C {{\n\
                 enum Color = Red | Green | Blue\n\
                 var v: set Color\n\
                 init {{ no v }}\n\
                 behavior step() {{\n  update {{\n    let {binding}\n    v = {value}\n  }}\n}}\n}}\n"
            ),
        );
        let (code, stdout, stderr) = run(&["coverage", path.to_str().unwrap()]);
        assert_eq!(code, Some(0), "{binding}; {value}: {stderr}{stdout}");
        let report: serde_json::Value = serde_json::from_str(&stdout).unwrap();
        assert_eq!(report["branchCoverage"], "complete", "{stdout}");
        let branches = report["actions"][0]["branches"].as_array().unwrap();
        assert_eq!(branches.len(), 1, "{binding}; {value}: {stdout}");
        assert_eq!(branches[0]["binding"], "c", "{stdout}");
        for arm in ["then", "else"] {
            assert_eq!(
                branches[0][arm]["verdict"], "reachable",
                "{binding}; {value}: {stdout}"
            );
        }
    }
}
