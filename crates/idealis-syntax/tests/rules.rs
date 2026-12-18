//! Business rules written next to the properties that check them (plan 0164).
use idealis_syntax::Expectation;

const FLAT: &str = "model Ack {
  enum Post = P1 | P2
  var acked: set Post
  var applied: set Post
  init { no acked, no applied }
  behavior apply(p: Post) { update { applied = applied + p } }
  behavior ack(p: Post) {
    guard { p in applied }
    update { acked = acked + p }
  }
  invariant #AckAfterWrite { acked in applied }
  reachable #AllAcked expect reachable { acked = Post }
  reachable Lost expect unreachable { some acked - applied }
  scope steps = 4
}\n";

const RULED: &str = "model Ack {
  enum Post = P1 | P2
  var acked: set Post
  var applied: set Post
  init { no acked, no applied }
  behavior apply(p: Post) { update { applied = applied + p } }
  behavior ack(p: Post) {
    guard { p in applied }
    update { acked = acked + p }
  }
  rule #microblog.ack-after-write {
    context = #consumer
    text = {
      en: \"Every acknowledged post has been applied.\",
      ja: \"ACK 済みの投稿は反映済みである。\",
    }
    terms = [#ack, #applied]

    invariant #AckAfterWrite { acked in applied }
    reachable #AllAcked expect reachable { acked = Post }
  }
  reachable Lost expect unreachable { some acked - applied }
  scope steps = 4
}\n";

#[test]
fn a_rule_holds_properties_without_changing_the_model() {
    let flat = idealis_syntax::parse(FLAT).unwrap();
    let mut ruled = idealis_syntax::parse(RULED).unwrap_or_else(|error| panic!("{error}"));
    let rules = std::mem::take(&mut ruled.rules);
    assert_eq!(format!("{ruled:?}"), format!("{flat:?}"));
    let [rule] = rules.as_slice() else {
        panic!("{rules:?}")
    };
    assert_eq!(rule.id, "microblog.ack-after-write");
    assert_eq!(rule.context.as_deref(), Some("consumer"));
    assert_eq!(rule.terms, ["ack", "applied"]);
    let checks: Vec<_> = rule
        .checks
        .iter()
        .map(|check| (check.name.as_str(), check.expect))
        .collect();
    assert_eq!(
        checks,
        [
            ("AckAfterWrite", Expectation::Holds),
            ("AllAcked", Expectation::Reachable)
        ]
    );
}

#[test]
fn model_rules_reads_rules_without_checking_the_model() {
    let (rules, symbols) = idealis_syntax::model_rules(RULED).unwrap();
    let parsed = idealis_syntax::parse(RULED).unwrap().rules;
    assert_eq!(format!("{rules:?}"), format!("{parsed:?}"));
    // A composition root names instances the plain parser does not know.
    let source = RULED.replace("acked in applied", "east.acked in applied");
    assert!(idealis_syntax::parse(&source).is_err());
    let (lexical, _) = idealis_syntax::model_rules(&source).unwrap();
    assert_eq!(lexical[0].checks.len(), 2);
    let kinds: Vec<_> = symbols
        .iter()
        .map(|symbol| (symbol.kind, symbol.id.as_str(), symbol.definition))
        .collect();
    assert_eq!(
        kinds,
        [
            ("rule", "microblog.ack-after-write", true),
            ("context", "consumer", false),
            ("term", "ack", false),
            ("term", "applied", false),
        ]
    );
}

#[test]
fn a_rule_rejects_what_it_cannot_claim() {
    for (before, after, message) in [
        ("    terms = [#ack, #applied]\n", "", "at least one term"),
        ("    text = {", "    note = {", "only properties"),
        (
            "    reachable #AllAcked",
            "    var extra: set Post\n    reachable #AllAcked",
            "only properties",
        ),
        (
            "    invariant #AckAfterWrite { acked in applied }\n    reachable #AllAcked expect reachable { acked = Post }\n",
            "",
            "at least one property",
        ),
        (
            "\n  }\n  reachable Lost",
            "\n  reachable Lost",
            "not closed",
        ),
    ] {
        let source = RULED.replace(before, after);
        assert_ne!(source, RULED, "{before}");
        let error = idealis_syntax::parse(&source).unwrap_err().to_string();
        assert!(error.contains(message), "{before}: {error}");
    }
}

#[test]
fn a_rule_names_an_eventually_always_property_after_always() {
    let source = "model Settle {
  var done: one Bool
  init { not done }
  behavior finish() { update { done = true } }
  rule #settles {
    text = { en: \"Work settles.\" }
    terms = [#work]
    eventually always Settles expect holds with { weak finish } { done }
  }
  scope steps = 2
}\n";
    for rules in [
        idealis_syntax::parse(source)
            .unwrap_or_else(|error| panic!("{error}"))
            .rules,
        idealis_syntax::model_rules(source).unwrap().0,
    ] {
        let checks: Vec<_> = rules[0]
            .checks
            .iter()
            .map(|check| (check.name.as_str(), check.expect))
            .collect();
        assert_eq!(checks, [("Settles", Expectation::Holds)]);
    }
}
