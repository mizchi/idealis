use idealis_check::explain::{Explanation, Phase, explain_file};

fn explain(source: &str) -> Vec<Explanation> {
    // Tests run on parallel threads and several write the same source. A path
    // keyed by the content let one test truncate the file while another read
    // it, so each call gets its own file.
    static CALLS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let call = CALLS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let directory =
        std::env::temp_dir().join(format!("idealis-explain-{}-{call}", std::process::id(),));
    std::fs::create_dir_all(&directory).unwrap();
    let path = directory.join(format!("{:x}.ideal", fxhash(source)));
    std::fs::write(&path, source).unwrap();
    explain_file(path.to_str().unwrap(), 100_000)
}

fn fxhash(text: &str) -> u64 {
    text.bytes().fold(0xcbf29ce484222325, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x100000001b3)
    })
}

fn only(source: &str) -> Explanation {
    let mut explanations = explain(source);
    assert_eq!(explanations.len(), 1, "{explanations:#?}");
    explanations.remove(0)
}

const SLOT: &str = "model Booking {
  data Hour = Nat where { value <= 3 }
  data Slot = { start: Hour, end: Hour } where { start.value <= end.value }
  var slot: lone Slot
  init { no slot }
  behavior book(s: Hour, e: Hour) {
    guard { no slot GUARD }
    update { slot = Slot { start: s, end: e } }
  }
  behavior shorten() {
    guard { some slot, slot.end.value > slot.start.value }
    update {
      slot = Slot {
        start: slot.start,
        end: Hour(slot.end.value - 1)COMMA
      }
    }
  }
  reachable Shortened { slot = Slot { start: Hour(0), end: Hour(2) } }
  scope Int = 0..3, steps = 3
}\n";

#[test]
fn a_valid_model_has_nothing_to_explain() {
    let source = SLOT
        .replace(" GUARD", ", s.value <= e.value")
        .replace("COMMA", "");
    assert!(explain(&source).is_empty());
}

#[test]
fn a_trailing_comma_in_a_record_value_is_accepted() {
    // Plan 0164: every comma-separated list takes a trailing comma.
    let source = SLOT
        .replace(" GUARD", ", s.value <= e.value")
        .replace("COMMA", ",");
    assert!(explain(&source).is_empty());
}

#[test]
fn a_where_broken_by_parameters_names_the_type_the_behavior_and_the_path() {
    let source = SLOT.replace(" GUARD", "").replace("COMMA", "");
    let explanation = only(&source);
    assert_eq!(explanation.phase, Phase::Runtime);
    assert_eq!(explanation.code, "domain");
    // The fix goes into the guard of `book`, on the line after its head.
    assert_eq!(explanation.line, 7);
    assert!(explanation.excerpt.contains("guard"));
    let subject = explanation.subject.as_ref().unwrap();
    assert_eq!(subject.var.as_deref(), Some("slot"));
    assert_eq!(subject.declaration.as_deref(), Some("Slot"));
    assert_eq!(subject.behavior.as_deref(), Some("book"));
    assert_eq!(explanation.trace.len(), 1);
    assert_eq!(explanation.trace[0].behavior, "book");
}

const COUNTER: &str = "model Counter {
  enum Client = A | B
  var used: Client -> one Nat
  var total: one Nat
  init { used = Client -> 0, total = 0 }
  behavior call(c: Client) {
    guard { c.used < 2 GUARD }
    update {
      UPDATE
    }
  }
  invariant Within { all c: Client | c.used <= 2 }
  scope Int = 0..2, steps = 6
}\n";

const BOTH: &str = "    used = used ++ c -> (c.used + 1)\n    total = total + 1";

#[test]
fn a_comma_between_assignments_has_nothing_to_explain() {
    // Commas separate the statements of `update` (#323).
    let source = COUNTER.replace(" GUARD", ", total < 2").replace(
        "UPDATE",
        "    used = used ++ c -> (c.used + 1), total = total + 1",
    );
    assert!(explain(&source).is_empty(), "{:#?}", explain(&source));
}

#[test]
fn a_let_after_an_assignment_is_moved_first() {
    let source = COUNTER.replace(" GUARD", ", total < 2").replace(
        "UPDATE",
        "    total = total + 1\n    let next = c.used + 1\n    used = used ++ c -> next",
    );
    let explanation = only(&source);
    assert_eq!(explanation.code, "let-order");
    assert_eq!(explanation.line, 10);
}

#[test]
fn an_arrow_without_parentheses_points_at_the_assignment() {
    let source = COUNTER.replace(" GUARD", ", total < 2").replace(
        "UPDATE",
        "    used = used ++ c -> c.used + 1\n    total = total + 1",
    );
    let explanation = only(&source);
    assert_eq!(explanation.phase, Phase::Type);
    assert_eq!(explanation.code, "arrow-precedence");
    assert_eq!(explanation.line, 9);
    assert!(
        explanation.fixes[0]
            .replacement
            .as_deref()
            .unwrap()
            .contains("c -> (c.used + 1)")
    );
}

#[test]
fn an_integer_leaving_the_scope_names_the_var_the_value_and_the_range() {
    let source = COUNTER.replace(" GUARD", "").replace("UPDATE", BOTH);
    let explanation = only(&source);
    assert_eq!(explanation.code, "scope-exit");
    let subject = explanation.subject.as_ref().unwrap();
    assert_eq!(subject.var.as_deref(), Some("total"));
    assert_eq!(subject.behavior.as_deref(), Some("call"));
    assert_eq!(explanation.range.as_deref(), Some("0..2"));
    assert_eq!(explanation.line, 7);
    assert_eq!(explanation.trace.len(), 3);
}

#[test]
fn a_second_binder_is_accepted() {
    let source = "model Access {
  enum User = U1 | U2
  enum Group = G1 | G2
  var member: User -> set Group
  var admin: set Group
  init { no member, admin = G1 }
  behavior join(u: User, g: Group) {
    guard { g not in u.member }
    update { member = member + u -> g }
  }
  invariant NoAdmins { all u: User, g: Group | g in admin implies g not in u.member }
  scope steps = 3
}\n";
    // Plan 0164: one quantifier binds several variables.
    assert!(explain(source).is_empty());
}

#[test]
fn fairness_items_may_be_separated_by_commas() {
    let source = "model Tick {
  var n: one Nat
  init { n = 0 }
  behavior up() { guard { n < 2 } update { n = n + 1 } }
  behavior down() { guard { n > 0 } update { n = n - 1 } }
  leads_to Returns with { weak down, weak up } { n = 2 } { n = 0 }
  scope Int = 0..2, steps = 6
}\n";
    // #326: like every other block, not an error to explain.
    assert!(explain(source).is_empty());
}

const REVIEW: &str = "model Review {
  enum Reviewer = R1 | R2
  variant Status = Draft | InReview(Reviewer) | Approved(Reviewer)
  var status: one Status
  init { status = INIT }
  behavior submit(r: Reviewer) { guard { is(status, Draft) } update { status = InReview(r) } }
  behavior approve() {
    guard { is(status, InReview) }
    update { status = APPROVE }
  }
  reachable ByR2 { status = Approved(R2) }
  scope steps = 3
}\n";

#[test]
fn a_payload_passed_to_a_constructor_offers_the_alternatives() {
    let guarded = REVIEW
        .replace("INIT", "Draft()")
        .replace("APPROVE", "Approved(payload(status, InReview))");
    // The guard confirms the case (#396).
    assert!(explain(&guarded).is_empty());
    let source = guarded.replace("guard { is(status, InReview) }", "guard { some Reviewer }");
    let explanation = only(&source);
    assert_eq!(explanation.code, "payload-single-value");
    assert_eq!(explanation.line, 9);
    assert!(explanation.fixes.len() >= 2);
    assert!(explanation.fixes[0].description.contains("is(x, Tag)"));
}

#[test]
fn a_bare_tag_asks_for_parentheses() {
    let source = REVIEW.replace("INIT", "Draft").replace(
        "APPROVE",
        "if { status = InReview(R1) } then Approved(R1) else Approved(R2)",
    );
    let explanation = only(&source);
    assert_eq!(explanation.code, "tag-parentheses");
    assert_eq!(explanation.line, 5);
    assert_eq!(
        explanation.fixes[0].replacement.as_deref().map(str::trim),
        Some("init { status = Draft() }")
    );
}

#[test]
fn a_lone_relation_given_a_second_value_names_the_multiplicity() {
    let source = "model Lend {
  enum Book = B1 | B2
  enum Member = M1 | M2
  var loans: Book -> lone Member
  init { no loans }
  behavior lend(b: Book, m: Member) {
    guard { m not in b.loans }
    update { loans = loans + b -> m }
  }
  reachable BothLent { some B1.loans and some B2.loans }
  scope steps = 3
}\n";
    let explanation = only(source);
    assert_eq!(explanation.code, "multiplicity");
    let subject = explanation.subject.as_ref().unwrap();
    assert_eq!(subject.var.as_deref(), Some("loans"));
    assert_eq!(subject.declaration.as_deref(), Some("lone"));
    assert_eq!(subject.behavior.as_deref(), Some("lend"));
}

#[test]
fn json_and_text_share_one_explanation() {
    let source = COUNTER.replace(" GUARD", ", total < 2").replace(
        "UPDATE",
        "    total = total + 1\n    let next = c.used + 1\n    used = used ++ c -> next",
    );
    let explanation = only(&source);
    let json = serde_json::to_value(&explanation).unwrap();
    assert_eq!(json["code"], "let-order");
    assert_eq!(json["phase"], "syntax");
    let text = idealis_check::explain::render_text(&[explanation]);
    assert!(text.contains(":10:"));
    assert!(text.contains("let next = c.used + 1"));
    assert!(text.contains("fix:"));
}

const RUNAWAY: &str = "model Counter {
  var n: one Nat
  init { n = 0 }
  behavior inc() { update { n = n + 1 } }
  scope Int = 0..3, steps = 6
}\n";

/// A search cut short by `--max-states` has not shown the model is clear, so
/// it neither reports "No errors" nor exits 0.
#[test]
fn a_search_cut_short_is_not_a_clean_model() {
    let directory =
        std::env::temp_dir().join(format!("idealis-explain-cut-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let path = directory.join("counter.ideal");
    std::fs::write(&path, RUNAWAY).unwrap();
    let run = |extra: &[&str]| {
        std::process::Command::new(env!("CARGO_BIN_EXE_idealis-check"))
            .arg("explain")
            .arg(&path)
            .args(extra)
            .output()
            .unwrap()
    };
    let full = run(&[]);
    assert_eq!(full.status.code(), Some(1), "{full:?}");
    let cut = run(&["--max-states", "2"]);
    assert_eq!(cut.status.code(), Some(3), "{cut:?}");
    let text = String::from_utf8_lossy(&cut.stdout);
    assert!(!text.contains("No errors"), "{text}");
    assert!(text.contains("2 states"), "{text}");
}

#[test]
fn a_value_outside_a_range_sort_names_the_range() {
    // #271 review: a range sort has no `where`; the explanation names its
    // range instead.
    let explanation = only(
        "model Calendar {
  derive maxMonth = 2
  entity Month = 1..maxMonth
  var now: one Month
  var past: set Month
  init { now = 1, no past }
  behavior skip() { update { past = union(past, now + 2) } }
  reachable Skipped { some past }
  scope Int = 0..3, steps = 4
}\n",
    );
    assert_eq!(explanation.code, "domain");
    for text in [&explanation.summary, &explanation.rule] {
        assert!(!text.contains("where"), "{text}");
    }
    assert!(
        explanation.summary.contains("`Month = 1..maxMonth`"),
        "{}",
        explanation.summary
    );
    assert!(
        explanation.fixes[0].description.contains("1..maxMonth"),
        "{:?}",
        explanation.fixes
    );
}

#[test]
fn a_syntax_error_in_an_unless_condition_explains_the_condition_layout() {
    // `unless` on the declaration's line and on its own line read the same.
    for layout in [
        "always reachable Ends { done = }",
        "always reachable Ends { done } unless { done = }",
        "always reachable Ends(end: Bool) { done = }",
        "always reachable Ends { done }\n  unless { done = }",
        "deadlock Stuck unless { done = }",
        "deadlock Stuck\n  unless { done = }",
    ] {
        let source = format!(
            "model Flag {{\nvar done: one Bool\ninit {{ not done }}\n\
             behavior finish() {{ guard {{ not done }} update {{ done = true }} }}\n{layout}\n}}\n"
        );
        let explanation = only(&source);
        assert!(
            explanation.rule.starts_with("Conditions are separated"),
            "{layout}: {explanation:#?}"
        );
    }
}

/// The behavior of a scope exit is found by its declaration, also when it
/// is spaced unusually or is one alternative of a `when … includes`
/// behavior (#275), whose action name is not written anywhere.
#[test]
fn a_scope_exit_points_at_the_declaration_of_its_behavior() {
    let spaced = only(
        "model M {
  var n: one Nat
  init { n = 0 }

  behavior  bump () {
    update { n = n + 2 }
  }
  scope Int = 0..3, steps = 3
}\n",
    );
    assert_eq!(spaced.code, "scope-exit");
    assert_eq!(spaced.line, 5, "{spaced:#?}");
    let alternative = only(
        "model M {
  enum Mode = X | Y
  var n: one Nat
  var mode: one Mode
  init { n = 0, mode = X }
  behavior up() {
    update { n = n + 2 }
  }
  behavior down() {
    update { n = n + 2 }
  }
  behavior go() {
    when { mode = X } includes up()
    or when { mode = Y } includes down()
  }
  not step up, down
  scope Int = 0..3, steps = 3
}\n",
    );
    assert_eq!(alternative.code, "scope-exit");
    assert_eq!(alternative.line, 12, "{alternative:#?}");
    // A behavior without a guard keeps its own line, even when an indented
    // declaration with a guard follows it (review of #291).
    let unguarded = only(
        "model M {
  var n: one Nat
  init { n = 0 }

  behavior  bump () {
    update { n = n + 2 }
  }
  behavior idle() {
    guard { n = 9 }
    update { n = n }
  }
  scope Int = 0..3, steps = 3
}\n",
    );
    assert_eq!(unguarded.code, "scope-exit");
    assert_eq!(unguarded.line, 5, "{unguarded:#?}");
}

const SMALL_COUNTER: &str = "model Counter {
  data Small = Nat where { value <= 2 }
  var x: one Nat
  var s: one Small
  init { x = 0, s = Small(0) }
  behavior inc() {
    guard { x < 2 }
    update { x = x + 1 }
  }
DECLARATION
  scope Int = 0..2, steps = 2
}
";

fn counter(declaration: &str) -> Explanation {
    only(&SMALL_COUNTER.replace("DECLARATION", declaration))
}

#[test]
fn expect_after_on_says_where_expect_goes() {
    let explanation = counter("  transition T on inc expect holds { x > 0 }");
    assert_eq!(
        explanation.summary,
        "T: expect comes right after the name: transition T expect … on inc { … }"
    );
    assert!(
        explanation
            .rule
            .starts_with("`transition Name [expect holds|violated] [on behavior]")
    );
}

#[test]
fn expect_after_the_body_says_where_expect_goes() {
    let explanation = counter("  invariant I { x <= 2 } expect holds");
    assert!(
        explanation
            .summary
            .starts_with("expect comes right after a property's name")
    );
    assert!(
        explanation
            .rule
            .starts_with("`invariant Name [expect holds|violated] { … }`")
    );
}

#[test]
fn an_error_in_a_declaration_head_inside_a_model_gets_that_declarations_rule() {
    let explanation = counter("  data A = Nat where value <= 2");
    assert!(
        explanation
            .rule
            .contains("the constraints of `where` sit in braces"),
        "{explanation:#?}"
    );
    assert!(!explanation.rule.contains("At the top level"));
}

#[test]
fn no_in_update_asks_for_none() {
    let explanation =
        counter("  behavior clear() {\n    guard { x > 0 }\n    update { no x }\n  }");
    assert_eq!(
        explanation.summary,
        "update assigns: write x = none to empty x (no x is a condition, for guard and init)"
    );
}

/// `twice'` is no assignment to an undeclared variable (#417).
#[test]
fn a_prime_after_something_that_is_no_variable_keeps_its_message() {
    for update in ["x = twice'", "let next = twice'  x = 0"] {
        let explanation = counter(&format!(
            "  derive twice = x + x\n  behavior bad() {{\n    update {{ {update} }}\n  }}"
        ));
        assert_eq!(
            explanation.summary,
            "twice': only a var has a value after the step, and twice is not one"
        );
    }
}

#[test]
fn comparing_a_wrapped_number_with_an_integer_points_at_value() {
    let equal = counter("  invariant E { s = x }");
    assert!(
        equal
            .summary
            .ends_with("Small wraps Nat, so read its number as x.value, or make one with Small(n)"),
        "{equal:#?}"
    );
    let less = counter("  invariant L { x < s }");
    assert!(
        less.summary
            .ends_with("Small wraps Nat, so read its number as x.value"),
        "{less:#?}"
    );
}

#[test]
fn assigning_a_field_asks_to_rebuild_the_value() {
    let explanation = counter(
        "  data Pair = { a: Small, b: Small }\n  var p: lone Pair\n  behavior setA() {\n    guard { some p }\n    update { p.a = Small(0) }\n  }",
    );
    assert_eq!(
        explanation.summary,
        "update assigns whole variables: write p = p with { a: value }"
    );
}

#[test]
fn a_wrapped_number_in_where_asks_for_value() {
    let explanation = counter("  data Range = { lo: Small, hi: Small } where { lo <= hi }");
    assert!(
        explanation
            .summary
            .ends_with("Small wraps a number, so write lo.value"),
        "{explanation:#?}"
    );
}

#[test]
fn a_binding_inside_after_in_a_form_it_does_not_go_into_points_at_the_join_form() {
    let accepted = explain(&SMALL_COUNTER.replace(
        "DECLARATION",
        "  transition T on inc {\n    let old = s\n    after(old.value) >= 0\n  }",
    ));
    assert!(accepted.is_empty(), "{accepted:#?}");
    let explanation =
        counter("  transition T on inc {\n    let old = s\n    after(max(old.value)) >= 0\n  }");
    assert!(
        explanation
            .summary
            .ends_with("for other forms write name.after(r)"),
        "{explanation:#?}"
    );
}

#[test]
fn two_row_assignments_to_one_relation_point_at_a_single_assignment() {
    let explanation = counter(
        "  enum K = K1 | K2\n  var pairs: K -> set K\n  behavior move(a: K, b: K) {\n    guard { a != b }\n    update {\n      pairs[a] = none\n      pairs[b] = a\n    }\n  }",
    );
    assert!(
        explanation
            .summary
            .contains("pairs assigned twice: assign it once; to change two rows"),
        "{explanation:#?}"
    );
}

#[test]
fn a_result_outside_its_transition_names_the_behavior() {
    let source = "model Shop {
  var gold: one Nat
  init { gold = 1 }
  behavior buy() -> bought: Bool {
    update { if { gold > 0 } then { gold = gold - 1 } }
    return gold > 0
  }
  invariant Always { bought }
  scope Int = 0..1
}\n";
    let explanation = only(source);
    assert_eq!(explanation.code, "result-outside-transition");
    assert_eq!(explanation.line, 8);
    assert!(explanation.rule.contains("transition Name on buy"));
    let read = source.replace("invariant Always {", "transition Paid on buy {");
    assert!(explain(&read.replace("{ bought }", "{ bought iff gold = 1 }")).is_empty());
}
