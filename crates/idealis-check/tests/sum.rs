// `sum(x: S | e)` (plan 0166): the sum of an integer over the atoms of a
// finite sort or set. Each model is checked against the same model with
// the sum expanded by hand; every checker must give the same verdicts.
use std::path::PathBuf;
use std::process::Command;

const HEADER: &str = "model Ledger {\n\
     enum Month = M1 | M2 | M3\n\
     rel amount: Month -> one Nat\n\
     fact { amount = M1 -> 1 + M2 -> 2 + M3 -> 4 }\n\
     var paid: set Month\n\
     var pending: set Month\n\
     var total: one Nat\n\
     init { no paid, no pending, total = 0 }\n\
     behavior bill(m: Month) {\n\
       guard { m not in paid, m not in pending }\n\
       update { pending = pending + m }\n\
     }\n";

fn amount_of(set: &str) -> String {
    format!(
        "(if {{ M1 in {set} }} then 1 else 0) + (if {{ M2 in {set} }} then 2 else 0) + (if {{ M3 in {set} }} then 4 else 0)"
    )
}

/// The ledger with every `SUM(set)` replaced by `sum` or its expansion.
fn ledger(expand: bool) -> String {
    let sum = |set: &str| {
        if expand {
            amount_of(set)
        } else {
            format!("sum(m: {set} | m.amount)")
        }
    };
    format!(
        "{}\
         behavior transfer() {{\n\
           guard {{ some pending }}\n\
           update {{ total = total + {}\n paid = paid + pending\n pending = none }}\n\
         }}\n\
         invariant PaidWithin {{ {} <= 7 }}\n\
         invariant TotalMatches {{ total = {} }}\n\
         invariant NeverAll expect violated {{ {} < 7 }}\n\
         invariant Everything {{ {} = 7 }}\n\
         reachable PaidFive {{ {} = 5 }}\n\
         reachable NothingPaid {{ {} = 0 }}\n\
         reachable PaidSix expect unreachable {{ {} = 6, M1 in paid }}\n\
         scope Int = 0..7\n}}\n",
        HEADER,
        sum("pending"),
        sum("paid"),
        sum("paid"),
        sum("paid"),
        sum("Month"),
        sum("paid"),
        sum("paid"),
        sum("paid"),
    )
}

fn write(name: &str, source: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!("sum-{name}-{}.ideal", std::process::id()));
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

/// `(question, checker, verdict or "unsupported: reason")`, sorted.
fn verdicts(stdout: &str) -> Vec<(String, String, String)> {
    let report: serde_json::Value =
        serde_json::from_str(stdout).unwrap_or_else(|error| panic!("{error}: {stdout}"));
    let mut out = Vec::new();
    for entry in report.as_array().unwrap() {
        let question = entry["question"].as_str().unwrap().to_owned();
        for answer in entry["answers"].as_array().into_iter().flatten() {
            out.push((
                question.clone(),
                answer["checker"].as_str().unwrap().to_owned(),
                answer["verdict"].as_str().unwrap().to_owned(),
            ));
        }
        for answer in entry["unsupported"].as_array().into_iter().flatten() {
            out.push((
                question.clone(),
                answer["checker"].as_str().unwrap().to_owned(),
                format!("unsupported: {}", answer["reason"].as_str().unwrap()),
            ));
        }
    }
    out.sort();
    out
}

fn check_all(name: &str, source: &str) -> Vec<(String, String, String)> {
    let path = write(name, source);
    let (code, stdout, stderr) = run(&[path.to_str().unwrap(), "--checker", "all"]);
    assert_eq!(code, Some(0), "{name}: {stderr}\n{stdout}");
    verdicts(&stdout)
}

fn verdict(all: &[(String, String, String)], question: &str, checker: &str) -> String {
    all.iter()
        .find(|(q, c, _)| q == question && c == checker)
        .map(|(_, _, v)| v.clone())
        .unwrap_or_else(|| panic!("no {checker} answer for {question}: {all:?}"))
}

#[test]
fn sum_over_a_set_matches_the_hand_expanded_ledger() {
    let summed = check_all("ledger", &ledger(false));
    let expanded = check_all("ledger-expanded", &ledger(true));
    for checker in ["reference", "explicit", "rprob"] {
        for (question, expected) in [
            ("PaidWithin", "holds"),
            ("TotalMatches", "holds"),
            ("NeverAll", "violated"),
            ("Everything", "holds"),
            ("PaidFive", "reachable"),
            ("NothingPaid", "reachable"),
            ("PaidSix", "unreachable"),
        ] {
            assert_eq!(
                verdict(&summed, question, checker),
                expected,
                "{checker} {question}: {summed:?}"
            );
            assert_eq!(
                verdict(&expanded, question, checker),
                expected,
                "{checker} {question} (expanded): {expanded:?}"
            );
        }
    }
    // Every checker that answers the expanded ledger answers `sum` the same
    // way, or declines it with a reason instead of passing it.
    for (question, checker, expected) in &expanded {
        if expected.starts_with("unsupported") {
            continue;
        }
        let got = verdict(&summed, question, checker);
        assert!(
            got == *expected || got.starts_with("unsupported: "),
            "{checker} {question}: {got} != {expected}"
        );
    }
}

#[test]
fn duplicate_values_count_once_per_binding_and_an_empty_set_sums_to_zero() {
    let source = "model Same {\n\
         enum Coin = A | B | C\n\
         rel worth: Coin -> one Nat\n\
         fact { worth = Coin -> 2 }\n\
         var held: set Coin\n\
         init { no held }\n\
         derive heldWorth = sum(c: held | c.worth)\n\
         behavior take(c: Coin) { guard { c not in held } update { held = held + c } }\n\
         behavior spend() { guard { sum(c: held | c.worth) >= 4 } update { held = none } }\n\
         invariant Six { sum(c: Coin | c.worth) = 6 }\n\
         invariant ViaDerive { heldWorth = 2 * #held }\n\
         invariant Shadowed { all c: Coin | c in held implies heldWorth >= c.worth }\n\
         transition SpendClears on spend { before(heldWorth) >= 4 and after(heldWorth) = 0 }\n\
         reachable SpendAtTwo expect unreachable { held = A, sum(c: held | c.worth) >= 4 }\n\
         invariant Even { sum(c: held | c.worth) = 2 * #held }\n\
         reachable Empty { sum(c: held | c.worth) = 0 }\n\
         reachable Four { sum(c: held | c.worth) = 4 }\n\
         invariant Constant { sum(c: Coin | 1) = 3 }\n\
         scope Int = 0..6\n}\n";
    let all = check_all("same", source);
    for checker in ["reference", "explicit", "rprob"] {
        for (question, expected) in [
            ("Six", "holds"),
            ("Even", "holds"),
            ("Empty", "reachable"),
            ("Four", "reachable"),
            ("Constant", "holds"),
            ("ViaDerive", "holds"),
            ("Shadowed", "holds"),
            ("SpendClears", "holds"),
            ("SpendAtTwo", "unreachable"),
        ] {
            assert_eq!(
                verdict(&all, question, checker),
                expected,
                "{checker} {question}: {all:?}"
            );
        }
    }
}

#[test]
fn sum_needs_one_integer_per_binding() {
    let source = format!(
        "{}invariant Bad {{ sum(m: Month | paid) = 0 }}\nscope Int = 0..7\n}}\n",
        HEADER
    );
    let path = write("bad", &source);
    let (code, stdout, stderr) = run(&[path.to_str().unwrap()]);
    assert_ne!(code, Some(0), "{stdout}");
    assert!(stderr.contains("sum needs exactly one integer"), "{stderr}");
}

#[test]
fn sum_survives_the_ir_with_the_same_verdicts() {
    let path = write("ir", &ledger(false));
    let (code, ir, stderr) = run(&["generate", path.to_str().unwrap(), "ir"]);
    assert_eq!(code, Some(0), "{stderr}");
    assert!(ir.contains("\"sum\""), "{ir}");
    let json = path.with_extension("json");
    std::fs::write(&json, &ir).unwrap();
    let from_source = verdicts(&run(&[path.to_str().unwrap()]).1);
    let (_, stdout, stderr) = run(&[json.to_str().unwrap()]);
    assert!(!stdout.is_empty(), "{stderr}");
    let from_ir = verdicts(&stdout);
    assert_eq!(from_source, from_ir);
    // The IR read back and written again is the same IR.
    let (model, _) = idealis_check::ir::parse(&ir).unwrap();
    let again = idealis_check::ir::to_ir(&model).unwrap();
    assert_eq!(
        serde_json::to_value(again).unwrap(),
        serde_json::from_str::<serde_json::Value>(&ir).unwrap()
    );
}

// The reference evaluator's estimate of the conditions one evaluation tests
// multiplies the body of a sum by the size of its sort, as it does for a
// quantifier: a million bindings of `a, b` times twenty days is declined.
#[test]
fn the_reference_evaluator_counts_the_bindings_of_a_sum() {
    let days: Vec<String> = (1..=20).map(|day| format!("D{day}")).collect();
    let source = format!(
        "model Days {{\n\
         enum Day = {}\n\
         var x: one Nat\n\
         init {{ x = 0 }}\n\
         behavior inc() {{ guard {{ x < 3 }} update {{ x = x + 1 }} }}\n\
         invariant Wide {{ all a, b: Nat | sum(d: Day | if {{ a + b >= x }} then 1 else 0) >= 0 }}\n\
         scope Int = 0..999\n}}\n",
        days.join(" | ")
    );
    let path = write("days", &source);
    let (code, stdout, stderr) = run(&[path.to_str().unwrap(), "--checker", "reference"]);
    assert_eq!(code, Some(2), "{stdout}{stderr}");
    assert!(
        stderr.contains(
            "Wide: quantifiers test 20000000 conditions per evaluation, more than 16777216"
        ),
        "{stderr}"
    );
}

#[test]
fn sum_over_signature_atoms_without_an_integer_scope() {
    // No `scope Int`: the bodies are counts. Alloy declines the sum with a
    // reason instead of answering.
    let source = "model Wallets {\n\
         entity Coin\n\
         var held: set Coin\n\
         init { no held }\n\
         behavior take(c: Coin) { guard { c not in held } update { held = held + c } }\n\
         invariant Count { sum(c: Coin | #(c & held)) = #held }\n\
         invariant Squared expect violated { sum(c: held | #held) = #held }\n\
         scope Coin = 3\n}\n";
    let all = check_all("wallets", source);
    for checker in ["reference", "explicit"] {
        assert_eq!(verdict(&all, "Count", checker), "holds", "{all:?}");
        assert_eq!(verdict(&all, "Squared", checker), "violated", "{all:?}");
    }
    assert_eq!(
        verdict(&all, "Count", "sat"),
        "unsupported: sum(x: S | e) has no Alloy lowering"
    );
}
