// An integer scope wider than 20 values (plan 0165). The parser used to
// refuse it for every checker because rprob packs every atom into 64 bits;
// now each checker reports what it can answer.
use std::path::PathBuf;
use std::process::Command;

fn write(name: &str, limit: i64) -> PathBuf {
    let path = std::env::temp_dir().join(format!("int-scope-{name}-{}.ideal", std::process::id()));
    std::fs::write(
        &path,
        format!(
            "model Poll {{\n\
             var tries: one Nat\n\
             init {{ tries = 0 }}\n\
             behavior retry() {{ guard {{ tries < {limit} }} update {{ tries = tries + 1 }} }}\n\
             invariant WithinLimit {{ tries <= {limit} }}\n\
             invariant NeverGivesUp expect violated {{ tries < {limit} }}\n\
             reachable GaveUp {{ tries = {limit} }}\n\
             scope Int = 0..{limit}\n}}\n"
        ),
    )
    .unwrap();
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

fn answers(stdout: &str, question: &str) -> Vec<(String, String)> {
    let report: serde_json::Value = serde_json::from_str(stdout).unwrap();
    let entry = report
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["question"] == question)
        .unwrap_or_else(|| panic!("no {question} in {stdout}"));
    let mut out: Vec<(String, String)> = entry["answers"]
        .as_array()
        .unwrap()
        .iter()
        .map(|answer| {
            (
                answer["checker"].as_str().unwrap().to_owned(),
                answer["verdict"].as_str().unwrap().to_owned(),
            )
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

#[test]
fn a_limit_of_fifty_is_checked_by_every_checker_that_fits_it() {
    let path = write("fifty", 50);
    let (code, stdout, stderr) = run(&[path.to_str().unwrap(), "--checker", "all"]);
    assert_eq!(code, Some(0), "{stderr}");
    let verdicts = answers(&stdout, "NeverGivesUp");
    for checker in ["reference", "explicit", "rprob"] {
        assert!(
            verdicts.contains(&(checker.to_owned(), "violated".to_owned())),
            "{checker}: {verdicts:?}"
        );
    }
    assert!(answers(&stdout, "WithinLimit").contains(&("explicit".to_owned(), "holds".to_owned())));
}

#[test]
fn rprob_declines_a_scope_beyond_its_universe_and_the_others_answer() {
    let path = write("hundred", 100);
    let (code, stdout, stderr) = run(&[path.to_str().unwrap(), "--checker", "all"]);
    assert_eq!(code, Some(0), "{stderr}");
    let verdicts = answers(&stdout, "GaveUp");
    assert!(
        verdicts.contains(&("reference".to_owned(), "reachable".to_owned())),
        "{verdicts:?}"
    );
    assert!(
        verdicts.contains(&("explicit".to_owned(), "reachable".to_owned())),
        "{verdicts:?}"
    );
    assert!(
        verdicts.contains(&(
            "rprob".to_owned(),
            "unsupported: more than 64 atoms in the universe".to_owned()
        )),
        "{verdicts:?}"
    );
}

#[test]
fn a_wide_scope_survives_the_ir() {
    let path = write("ir", 100);
    let (code, ir, stderr) = run(&["generate", path.to_str().unwrap(), "ir"]);
    assert_eq!(code, Some(0), "{stderr}");
    let json = path.with_extension("json");
    std::fs::write(&json, ir).unwrap();
    // The IR carries no expected verdicts, so NeverGivesUp's violation is
    // reported against the default `holds` (exit 1); the verdicts match.
    let (_, stdout, stderr) = run(&[json.to_str().unwrap()]);
    let reference = |question| answers(&stdout, question);
    assert!(
        reference("GaveUp").contains(&("reference".to_owned(), "reachable".to_owned())),
        "{stderr}"
    );
    assert!(reference("NeverGivesUp").contains(&("reference".to_owned(), "violated".to_owned())));
    assert!(reference("WithinLimit").contains(&("reference".to_owned(), "holds".to_owned())));
}

#[test]
fn the_parser_still_bounds_the_scope() {
    let path = std::env::temp_dir().join(format!("int-scope-huge-{}.ideal", std::process::id()));
    std::fs::write(
        &path,
        "model Huge {\n  var x: one Int\n  init { x = 0 }\n  scope Int = -32768..32768\n}\n",
    )
    .unwrap();
    let (code, _, stderr) = run(&[path.to_str().unwrap()]);
    assert_eq!(code, Some(2), "{stderr}");
    assert!(
        stderr.contains("Int = -32768..32768: at most one range of at most 65536 integers"),
        "{stderr}"
    );
    std::fs::write(
        &path,
        "model Huge {\n  var x: one Int\n  init { x = 0 }\n  scope Int = -32768..32767\n}\n",
    )
    .unwrap();
    let (code, _, stderr) = run(&[path.to_str().unwrap()]);
    assert_eq!(code, Some(0), "{stderr}");
}

fn keyed(name: &str, init: &str, limit: i64) -> PathBuf {
    let path = std::env::temp_dir().join(format!(
        "int-scope-keyed-{name}-{}.ideal",
        std::process::id()
    ));
    std::fs::write(
        &path,
        format!(
            "model Keyed {{\n\
             entity Client\n\
             var used: Client -> one Nat\n\
             init {{ {init} }}\n\
             behavior spend(c: Client) {{ guard {{ c.used < {limit} }} update {{ used = used ++ c -> (c.used + 1) }} }}\n\
             invariant WithinLimit {{ all c: Client | c.used <= {limit} }}\n\
             reachable OneSpent {{ some c: Client | c.used = {limit} }}\n\
             reachable StartsAtOne {{ some c: Client | c.used = 1 }}\n\
             scope Client = 2, Int = 0..{limit}\n}}\n"
        ),
    )
    .unwrap();
    path
}

// `all c: Client | c.used = 0` fixes the initial value like
// `used = Client -> 0`, so the checkers no longer enumerate every subset of
// Client x Int and filter it (2^102 candidates for Int = 0..50).
#[test]
fn a_per_key_initial_value_is_fixed_like_the_product() {
    let path = keyed("wide", "all c: Client | c.used = 0", 50);
    let (code, stdout, stderr) = run(&[path.to_str().unwrap(), "--checker", "reference"]);
    assert_eq!(code, Some(0), "{stderr}");
    assert!(
        answers(&stdout, "OneSpent").contains(&("reference".to_owned(), "reachable".to_owned()))
    );

    let quantified = keyed("small-all", "all c: Client | c.used = 0", 3);
    let product = keyed("small-product", "used = Client -> 0", 3);
    let all = |path: &PathBuf| {
        let (code, stdout, stderr) = run(&[path.to_str().unwrap(), "--checker", "all"]);
        assert_eq!(code, Some(0), "{stderr}");
        ["WithinLimit", "OneSpent", "StartsAtOne"].map(|question| answers(&stdout, question))
    };
    assert_eq!(all(&quantified), all(&product));
}

#[test]
fn a_per_key_constraint_still_chooses_among_initial_values() {
    let path = keyed("choice", "all c: Client | c.used <= 1", 3);
    let (code, stdout, stderr) = run(&[path.to_str().unwrap(), "--checker", "all"]);
    assert_eq!(code, Some(0), "{stderr}");
    for checker in ["reference", "explicit"] {
        assert!(
            answers(&stdout, "StartsAtOne").contains(&(checker.to_owned(), "reachable".to_owned())),
            "{checker}"
        );
    }
}

// The reference evaluator expands a quantifier over the whole integer
// scope in every state. Three nested quantifiers over 1,000 integers test
// two comparisons for each of a billion bindings, so it declines instead of
// running for hours; two nested quantifiers (two million tests) still run.
#[test]
fn the_reference_evaluator_declines_quantifiers_it_cannot_expand() {
    let path = std::env::temp_dir().join(format!("int-scope-triple-{}.ideal", std::process::id()));
    std::fs::write(
        &path,
        "model Triple {\n\
         var x: one Nat\n\
         init { x = 0 }\n\
         behavior inc() { guard { x < 3 } update { x = x + 1 } }\n\
         invariant Sums { all a, b, c: Nat | a + b + c >= x or a + b + c < x }\n\
         invariant Pairs { all a, b: Nat | a + b >= x or a + b < x }\n\
         scope Int = 0..999\n}\n",
    )
    .unwrap();
    let started = std::time::Instant::now();
    let (code, stdout, stderr) = run(&[path.to_str().unwrap(), "--checker", "reference"]);
    assert!(
        started.elapsed().as_secs() < 30,
        "took {:?}",
        started.elapsed()
    );
    assert_eq!(code, Some(2), "{stdout}{stderr}");
    assert!(
        stderr.contains(
            "Sums: quantifiers test 2000000000 conditions per evaluation, more than 16777216"
        ),
        "{stderr}"
    );

    let source = std::fs::read_to_string(&path).unwrap();
    let pairs: String = source
        .lines()
        .filter(|line| !line.contains("Sums"))
        .map(|line| format!("{line}\n"))
        .collect();
    std::fs::write(&path, pairs).unwrap();
    let (code, stdout, stderr) = run(&[path.to_str().unwrap(), "--checker", "reference"]);
    assert_eq!(code, Some(0), "{stderr}");
    assert!(answers(&stdout, "Pairs").contains(&("reference".to_owned(), "holds".to_owned())));
}

fn triple(name: &str, body: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!("int-scope-{name}-{}.ideal", std::process::id()));
    std::fs::write(
        &path,
        format!(
            "model Triple {{\n\
             var x: one Nat\n\
             init {{ x = 0 }}\n\
             behavior inc() {{ guard {{ x < 3 }} update {{ x = x + 1 }} }}\n\
             invariant Sums {{ all a, b, c: Nat | {body} }}\n\
             scope Int = 0..999\n}}\n"
        ),
    )
    .unwrap();
    path
}

// A quantifier still enumerates its bindings when its body tests nothing.
#[test]
fn an_empty_quantifier_body_still_counts_its_bindings() {
    let path = triple("empty-body", "{}");
    let started = std::time::Instant::now();
    let (code, _, stderr) = run(&[path.to_str().unwrap(), "--checker", "reference"]);
    assert!(
        started.elapsed().as_secs() < 30,
        "took {:?}",
        started.elapsed()
    );
    assert_eq!(code, Some(2), "{stderr}");
    assert!(
        stderr.contains("Sums: quantifiers test 1000000000 conditions"),
        "{stderr}"
    );
}

// dead-code explores without the enumerability check that ordinary checking
// runs first, so the exploration itself stops at the condition limit.
#[test]
fn dead_code_stops_at_the_condition_limit() {
    let path = triple("dead-code", "a + b + c >= 0");
    let started = std::time::Instant::now();
    let (_, stdout, stderr) = run(&["dead-code", path.to_str().unwrap()]);
    assert!(
        started.elapsed().as_secs() < 30,
        "took {:?}",
        started.elapsed()
    );
    assert!(stdout.contains("condition_limit"), "{stdout}{stderr}");
}
