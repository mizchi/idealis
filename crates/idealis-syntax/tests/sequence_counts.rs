//! `#q`, `some q` and `no q` on one sequence (#459): they ask how many
//! sequences there are, not how long one is, so they are refused.

fn model(property: &str) -> String {
    format!(
        "enum Job = A | B
sequence Queue = Job, max = 2
sequence Rows = Queue, max = 2
data Desk = {{ waiting: Queue }}
model Line {{
  enum Agent = Ann | Ben
  scope Int = 0..4
  var queue: one Queue
  var spare: lone Queue
  var rows: one Rows
  var desk: one Desk
  var seen: set Queue
  var own: Agent -> one Queue
  var lent: Agent -> lone Queue
  derive size(q: Queue) = len(q)
  derive many(s: set Queue) = #s
  derive any(s: set Queue) = bool {{ some s }}
  derive desks(s: set Desk) = #s.waiting
  derive rest = tail(queue)
  init {{ queue = Queue[], no spare, rows = Rows[], desk = Desk {{ waiting: Queue[] }}, no seen,
    own = Agent -> Queue[], no lent }}
  {property}
}}\n"
    )
}

fn error(item: &str) -> String {
    match idealis_syntax::parse(&model(item)) {
        Ok(_) => panic!("accepted {item}"),
        Err(error) => error.message,
    }
}

fn refused(item: &str, parts: &[&str]) {
    let message = error(item);
    for part in parts {
        assert!(message.contains(part), "{item}: {message}");
    }
}

#[test]
fn a_count_of_one_sequence_names_len() {
    for (count, shown) in [
        ("#queue", "queue"),
        ("#rest", "rest"),
        ("#desk.waiting", "this value"),
        ("#Ann.own", "this value"),
        ("#append(queue, A)", "this value"),
        ("#tail(queue)", "this value"),
        ("#Queue[A]", "this value"),
    ] {
        for item in [
            format!("invariant P {{ {count} <= 1 }}"),
            format!("invariant P {{ {count} = 1 }}"),
            format!("invariant P {{ 1 = {count} }}"),
            format!("invariant P {{ {count} + 1 > 0 }}"),
            format!("invariant P {{ (if {{ some seen }} then {count} else 0) >= 0 }}"),
            format!("behavior b() {{ guard {{ {count} < 2 }} update {{ seen = none }} }}"),
        ] {
            refused(
                &item,
                &[
                    &format!("and {shown} is one Queue, so this is always 1"),
                    "len(",
                ],
            );
        }
    }
    refused(
        "invariant P { all q: seen | #q = 1 }",
        &["q is one Queue, so this is always 1: write len(q) for its length"],
    );
    refused(
        "derive long(q: Queue) = #q\n  invariant P { long(queue) = 1 }",
        &["q is one Queue"],
    );
    refused(
        "transition T on b { #after(queue) = 1 }\n  behavior b() { update { seen = none } }",
        &["is one Queue"],
    );
    refused(
        "behavior b(q: Queue) { guard { q in seen } update { let n = #q\n desk = desk with { waiting: take(q, n) } } }",
        &["write len(q) for its length"],
    );
}

#[test]
fn a_count_of_at_most_one_sequence_names_len_and_some() {
    for (count, shown) in [
        ("#spare", "spare"),
        ("#at(rows, 0)", "this value"),
        ("#Ann.lent", "this value"),
    ] {
        refused(
            &format!("invariant P {{ {count} <= 1 }}"),
            &[
                &format!("and {shown} is at most one Queue, so this is 0 or 1"),
                "len(",
                "some ",
            ],
        );
    }
    // A guard that shows the value does not make the count useful.
    refused(
        "behavior b() { guard { some spare, #spare < 2 } update { seen = none } }",
        &["#", "Queue"],
    );
}

#[test]
fn some_and_no_of_one_sequence_name_len() {
    for (test, instead) in [
        ("some queue", "write len(queue) > 0"),
        ("no queue", "write len(queue) = 0"),
        ("one queue", "write len(queue)"),
        ("lone queue", "write len(queue)"),
        ("some desk.waiting", "write len(…) > 0"),
        ("no Ann.own", "write len(…) = 0"),
        ("not (no rest)", "write len(rest) = 0"),
    ] {
        for item in [
            format!("invariant P {{ {test} }}"),
            format!("reachable P {{ no seen and ({test}) }}"),
            format!("behavior b() {{ guard {{ {test} }} update {{ seen = none }} }}"),
        ] {
            refused(&item, &["is always one Queue", instead]);
        }
    }
}

#[test]
fn counts_that_tell_something_stay() {
    for item in [
        "invariant P { #seen <= 2 and some seen or no seen or lone seen }",
        "invariant P { #elements(queue) = len(queue) }",
        "invariant P { #(Agent.own) <= 2 }",
        "invariant P { #own = 2 }",
        "invariant P { some spare or no spare }",
        "invariant P { some at(rows, 0) implies len(at(rows, 0)) <= 2 }",
        "invariant P { some at(rows, 0) and some at(rows, 0) or no at(rows, 1) }",
        "invariant P { some Ann.lent or no Ann.lent or lone Ann.lent }",
        // A set parameter given one sequence.
        "invariant P { many(queue) = 1 }",
        "invariant P { any(queue) in Bool }",
        "invariant P { desks(desk) = 1 }",
        "invariant P { size(queue) <= 2 }",
        // Values that are not sequences have no length to confuse it with.
        "invariant P { #desk = 1 and some desk }",
        "invariant P { all a: Agent | #a = 1 and some a }",
        "behavior b() { guard { some spare } update { queue = spare } }",
        "behavior b() { guard { some spare, some spare } update { queue = spare } }",
    ] {
        if let Err(error) = idealis_syntax::parse(&model(item)) {
            panic!("{item}: {error}");
        }
    }
}
