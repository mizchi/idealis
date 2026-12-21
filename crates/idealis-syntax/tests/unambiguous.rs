//! Forms a reader wrote without noticing they meant something else (plan
//! 0172 and the user's decisions after it): an omitted multiplicity, a
//! chain of `implies`, and a primed name in a transition are errors that
//! name the form to write.

fn model(declarations: &str) -> String {
    format!(
        "model Desk {{
  enum Agent = A1 | A2
  enum Ticket = T1 | T2
  var owner: Ticket -> lone Agent
  var n: one Nat
  init {{ no owner, n = 0 }}
  behavior take(t: Ticket, a: Agent) {{
    guard {{ no t.owner }}
    update {{ owner[t] = a }}
  }}
  {declarations}
  scope Int = 0..2, steps = 2
}}\n"
    )
}

fn error(declarations: &str) -> String {
    let source = model(declarations);
    match idealis_syntax::parse(&source) {
        Ok(_) => panic!("accepted:\n{source}"),
        Err(error) => error.message,
    }
}

fn parses(declarations: &str) {
    let source = model(declarations);
    if let Err(error) = idealis_syntax::parse(&source) {
        panic!("{error}\n{source}");
    }
}

#[test]
fn a_binary_relation_names_the_multiplicity_of_its_right_side() {
    assert_eq!(
        error("var load: Agent -> Ticket"),
        "var load: write the multiplicity of the right side: Agent -> one Ticket, \
         Agent -> lone Ticket or Agent -> set Ticket"
    );
    parses("var load: Agent -> set Ticket");
}

#[test]
fn a_unary_relation_names_its_multiplicity() {
    assert_eq!(
        error("var count: Nat"),
        "var count: write a multiplicity: one Nat, lone Nat or set Nat"
    );
}

#[test]
fn a_chain_of_implies_needs_parentheses() {
    let message =
        error("invariant Same { some T1.owner implies n = 0 and n = 0 implies some T1.owner }");
    assert_eq!(
        message,
        "a chain of implies needs parentheses: write (p implies q) and (q implies p), or p implies (q implies r)"
    );
    parses("invariant Right { some T1.owner implies (n = 0 implies some T1.owner) }");
    parses("invariant Both { (some T1.owner implies n = 0) and (n = 0 implies some T1.owner) }");
    parses("invariant Conjunction { some T1.owner implies n = 0 and n <= 2 }");
}

#[test]
fn a_transition_reads_the_state_after_the_step_with_after() {
    assert_eq!(
        error("transition Takes on take { t.owner' = a }"),
        "Takes: write after(owner) for the value after the step; x' is not read in a transition"
    );
    parses("transition Takes on take { t.after(owner) = a }");
}

#[test]
fn a_var_that_init_never_mentions_is_listed() {
    let source = model("var inbox: set Ticket\n  var seen: set Ticket");
    let parsed = idealis_syntax::parse(&source).unwrap();
    assert_eq!(
        idealis_syntax::uninitialized_vars(&parsed),
        vec!["inbox", "seen"]
    );
    let all = model("");
    assert!(idealis_syntax::uninitialized_vars(&idealis_syntax::parse(&all).unwrap()).is_empty());
}

#[test]
fn a_let_name_inside_after_keeps_its_value_before_the_step() {
    let with = |body: &str| {
        let source = model(&format!(
            "var load: Agent -> set Ticket\n  transition Moves on take {{\n    let taker = a\n    {body}\n  }}"
        ))
        .replace("init {{ no owner, n = 0 }}", "init { no owner, n = 0 }")
        .replace("init { no owner, n = 0 }", "init { no owner, no load, n = 0 }");
        let parsed =
            idealis_syntax::parse(&source).unwrap_or_else(|error| panic!("{error}\n{source}"));
        format!("{:?}", parsed.transitions)
    };
    assert_eq!(
        with("t not in after(taker.load)"),
        with("t not in taker.after(load)")
    );
    assert_eq!(
        with("after(taker.load + taker.load) = after(taker.load)"),
        with("taker.after(load) + taker.after(load) = taker.after(load)")
    );
}
