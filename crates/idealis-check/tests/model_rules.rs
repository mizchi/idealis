//! A business rule written inside a model (plan 0164 S4) checks the same
//! properties, with the same expected verdicts and counterexamples, as the
//! same rule written in the specification with `claim`, and `spec-index`
//! resolves it in both directions.
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Command;

const SPEC: &str = r#"specification #ack {
  name = "Acknowledgement"
  model = "ack.ideal"
  term #ack.acked {
    kind = state
    name = "Acknowledged"
    description = "Posts the client was told about."
  }
  term #ack.applied {
    kind = state
    name = "Applied"
    description = "Posts written to the timeline."
  }
CLAIMED}
"#;

const CLAIMED_RULE: &str = r#"  rule #ack.after-write {
    text = "Every acknowledged post has been applied."
    terms = [#ack.acked, #ack.applied]
    claim #AckAfterWrite holds
    claim #NothingAcked violated
  }
"#;

const MODEL: &str = "model Ack {
  enum Post = P1 | P2
  var acked: set Post
  var applied: set Post
  init { no acked, no applied }
  behavior apply(p: Post) { update { applied = applied + p } }
  behavior ack(p: Post) {
    guard { p in applied }
    update { acked = acked + p }
  }
  RULE_OPEN
  invariant AckAfterWrite { acked in applied }
  invariant NothingAcked expect violated { no acked }
  RULE_CLOSE
  scope steps = 4
}\n";

const EMBEDDED_OPEN: &str = r#"rule #ack.after-write {
  text = "Every acknowledged post has been applied."
  terms = [#ack.acked, #ack.applied]
"#;

fn workspace(name: &str, embedded: bool) -> PathBuf {
    let root =
        std::env::temp_dir().join(format!("idealis-model-rules-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let (spec, open, close) = if embedded {
        (SPEC.replace("CLAIMED", ""), EMBEDDED_OPEN, "}")
    } else {
        (SPEC.replace("CLAIMED", CLAIMED_RULE), "", "")
    };
    std::fs::write(root.join("main.spec.ideal"), spec).unwrap();
    let model = MODEL
        .replace("RULE_OPEN", open)
        .replace("RULE_CLOSE", close);
    std::fs::write(root.join("ack.ideal"), model).unwrap();
    root
}

fn run(root: &Path, args: &[&str]) -> (i32, Value) {
    let output = Command::new(env!("CARGO_BIN_EXE_idealis-check"))
        .current_dir(root)
        .args(args)
        .output()
        .unwrap();
    let json = serde_json::from_slice(&output.stdout).unwrap_or_else(|_| {
        panic!(
            "{args:?}: {}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        )
    });
    (output.status.code().unwrap_or(-1), json)
}

#[test]
fn a_rule_in_the_model_checks_like_a_claim() {
    let claimed = workspace("claimed", false);
    let embedded = workspace("embedded", true);
    for args in [
        &[
            "traceability",
            "main.spec.ideal",
            "--rule",
            "#ack.after-write",
        ][..],
        &[
            "traceability",
            "main.spec.ideal",
            "--check",
            "ack.ideal",
            "NothingAcked",
        ][..],
        &["spec-check", "main.spec.ideal"][..],
    ] {
        let (claimed_code, claimed_json) = run(&claimed, args);
        let (embedded_code, embedded_json) = run(&embedded, args);
        assert_eq!(embedded_json, claimed_json, "{args:?}");
        assert_eq!(embedded_code, claimed_code, "{args:?}");
    }
    let (_, trace) = run(
        &embedded,
        &[
            "traceability",
            "main.spec.ideal",
            "--rule",
            "#ack.after-write",
        ],
    );
    let claims = trace["rules"][0]["claims"].as_array().unwrap();
    assert_eq!(claims.len(), 2, "{trace:#}");
    assert!(
        claims.iter().all(|claim| claim["status"] == "matched"),
        "{trace:#}"
    );
    // The same two-step counterexample as the claim: apply then ack.
    let commands = &claims[1]["evidence"]["trace"]["commands"];
    assert_eq!(commands.as_array().map(Vec::len), Some(2), "{trace:#}");
}

fn symbol<'a>(index: &'a Value, kind: &str, id: &str) -> &'a Value {
    index["symbols"]
        .as_array()
        .unwrap()
        .iter()
        .find(|symbol| symbol["kind"] == kind && symbol["id"] == id)
        .unwrap_or_else(|| panic!("no {kind} {id}: {index:#}"))
}

#[test]
fn spec_index_resolves_a_rule_in_the_model_both_ways() {
    let root = workspace("index", true);
    let (code, index) = run(
        &root,
        &["spec-index", "main.spec.ideal", "#ack.after-write"],
    );
    assert_eq!(code, 0, "{index:#}");
    let rule = symbol(&index, "rule", "ack.after-write");
    assert_eq!(rule["definitions"][0]["file"], "ack.ideal", "{rule:#}");
    assert_eq!(rule["definitions"][0]["line"], 11, "{rule:#}");
    let outgoing = rule["outgoing"].as_array().unwrap();
    for (kind, id) in [
        ("check", "ack.ideal::AckAfterWrite"),
        ("check", "ack.ideal::NothingAcked"),
        ("term", "ack.acked"),
        ("term", "ack.applied"),
    ] {
        assert!(
            outgoing
                .iter()
                .any(|target| target["kind"] == kind && target["id"] == id),
            "{kind} {id} not in {outgoing:#?}"
        );
    }

    let (_, index) = run(&root, &["spec-index", "main.spec.ideal", "#AckAfterWrite"]);
    let check = symbol(&index, "check", "ack.ideal::AckAfterWrite");
    assert!(
        check["incoming"]
            .as_array()
            .unwrap()
            .iter()
            .any(|source| source["kind"] == "rule" && source["id"] == "ack.after-write"),
        "{check:#}"
    );
    assert_eq!(check["definitions"][0]["file"], "ack.ideal", "{check:#}");
}

#[test]
fn a_rule_written_in_both_places_is_a_duplicate() {
    let root = workspace("duplicate", true);
    let spec = SPEC.replace("CLAIMED", CLAIMED_RULE);
    std::fs::write(root.join("main.spec.ideal"), spec).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_idealis-check"))
        .current_dir(&root)
        .args(["spec-index", "main.spec.ideal"])
        .output()
        .unwrap();
    assert_ne!(output.status.code(), Some(0), "{output:?}");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("duplicate rule ack.after-write"),
        "{stderr}"
    );
}

#[test]
fn rules_in_models_are_found_under_the_given_root() {
    let root = workspace("root", true);
    let parent = root.parent().unwrap();
    let name = root.file_name().unwrap().to_str().unwrap();
    let spec = format!("{name}/main.spec.ideal");
    let (code, trace) = run(
        parent,
        &[
            "traceability",
            &spec,
            "--rule",
            "#ack.after-write",
            "--root",
            name,
        ],
    );
    assert_eq!(code, 0, "{trace:#}");
    let (_, here) = run(
        &root,
        &[
            "traceability",
            "main.spec.ideal",
            "--rule",
            "#ack.after-write",
        ],
    );
    assert_eq!(trace["rules"], here["rules"]);

    let (code, index) = run(
        parent,
        &["spec-index", &spec, "#ack.after-write", "--root", name],
    );
    assert_eq!(code, 0, "{index:#}");
    let rule = symbol(&index, "rule", "ack.after-write");
    assert_eq!(rule["definitions"][0]["file"], "ack.ideal", "{rule:#}");
}

/// `workspace`, with one more property in the rule: a deadlock property
/// written in the model's rule, or claimed by the specification's rule.
fn deadlock_workspace(name: &str, embedded: bool) -> PathBuf {
    let root = workspace(name, embedded);
    let edit = |file: &str, from: &str, to: &str| {
        let path = root.join(file);
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains(from), "{file}: {from}");
        std::fs::write(&path, text.replacen(from, to, 1)).unwrap();
    };
    edit(
        "ack.ideal",
        "invariant NothingAcked",
        "deadlock NeverStuck unless { acked = Post }\ninvariant NothingAcked",
    );
    if !embedded {
        edit(
            "main.spec.ideal",
            "claim #NothingAcked violated",
            "claim #NeverStuck holds\n    claim #NothingAcked violated",
        );
    }
    root
}

#[test]
fn a_deadlock_property_in_a_rule_checks_like_a_claim() {
    let claimed = deadlock_workspace("deadlock-claimed", false);
    let embedded = deadlock_workspace("deadlock-embedded", true);
    let args = [
        "traceability",
        "main.spec.ideal",
        "--rule",
        "#ack.after-write",
    ];
    let (claimed_code, claimed_json) = run(&claimed, &args);
    let (embedded_code, embedded_json) = run(&embedded, &args);
    assert_eq!(embedded_json, claimed_json);
    assert_eq!(embedded_code, claimed_code);
    let claims = embedded_json["rules"][0]["claims"].as_array().unwrap();
    assert_eq!(claims.len(), 3, "{embedded_json:#}");
    let stuck = claims
        .iter()
        .find(|claim| claim["check"] == "NeverStuck")
        .unwrap_or_else(|| panic!("{embedded_json:#}"));
    assert_eq!(stuck["status"], "matched", "{embedded_json:#}");
}

/// `workspace`, with `unchecked` (#304) on one property of the rule.
fn unchecked_workspace(name: &str, embedded: bool, property: &str) -> PathBuf {
    let root = workspace(name, embedded);
    let path = root.join("ack.ideal");
    let text = std::fs::read_to_string(&path).unwrap();
    let from = format!("invariant {property} ");
    assert!(text.contains(&from), "{from}");
    std::fs::write(&path, text.replacen(&from, &format!("unchecked {from}"), 1)).unwrap();
    root
}

#[test]
fn an_unchecked_property_in_a_rule_checks_like_a_claim() {
    for (index, property) in ["AckAfterWrite", "NothingAcked"].into_iter().enumerate() {
        let claimed = unchecked_workspace(&format!("unchecked-claimed-{index}"), false, property);
        let embedded = unchecked_workspace(&format!("unchecked-embedded-{index}"), true, property);
        for args in [
            &[
                "traceability",
                "main.spec.ideal",
                "--rule",
                "#ack.after-write",
            ][..],
            &["spec-check", "main.spec.ideal"][..],
        ] {
            let (claimed_code, claimed_json) = run(&claimed, args);
            let (embedded_code, embedded_json) = run(&embedded, args);
            assert_eq!(embedded_json, claimed_json, "{property}: {args:?}");
            assert_eq!(embedded_code, claimed_code, "{property}: {args:?}");
        }
        let (_, trace) = run(
            &embedded,
            &[
                "traceability",
                "main.spec.ideal",
                "--rule",
                "#ack.after-write",
            ],
        );
        let claims = trace["rules"][0]["claims"].as_array().unwrap();
        assert_eq!(claims.len(), 2, "{property}: {trace:#}");
        for claim in claims {
            // An unchecked property gives no evidence either way.
            let status = if claim["check"] == property {
                "unknown"
            } else {
                "matched"
            };
            assert_eq!(claim["status"], status, "{property}: {trace:#}");
        }
    }
}
