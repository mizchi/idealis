//! `r[k] = e` in an update (#318): replace key `k`'s whole row of a binary
//! relation, also when `e` is empty, and `r ++ k -> e` rejected where it
//! would keep the old row instead.

fn model(behaviors: &str) -> String {
    format!(
        "model Snapshot {{
  entity Worker
  enum Mode = Idle | Busy
  var current: set Worker
  var snap: Worker -> set Worker
  var spare: Worker -> set Worker
  var mode: Worker -> lone Mode
  var count: Worker -> one Nat
  init {{ no current, no snap, no spare, no mode, count = Worker -> 0 }}
  {behaviors}
  scope Worker = 2, Int = 0..2
}}\n"
    )
}

fn parse(behaviors: &str) -> idealis_syntax::Model {
    let source = model(behaviors);
    idealis_syntax::parse(&source).unwrap_or_else(|error| panic!("{error}\n{source}"))
}

fn error(behaviors: &str) -> String {
    match idealis_syntax::parse(&model(behaviors)) {
        Ok(_) => panic!("accepted {behaviors}"),
        Err(error) => error.message,
    }
}

fn assignments(model: &idealis_syntax::Model, action: &str) -> String {
    let action = model
        .actions
        .iter()
        .find(|candidate| candidate.name == action)
        .unwrap();
    format!("{:?}", action.assignments)
}

/// The row assignment and its spelled-out form check to the same update.
fn same(row: &str, spelled: &str) {
    let by_row = parse(&format!(
        "behavior read(w: Worker) {{ update {{ {row} }} }}"
    ));
    let by_hand = parse(&format!(
        "behavior read(w: Worker) {{ update {{ {spelled} }} }}"
    ));
    assert_eq!(assignments(&by_row, "read"), assignments(&by_hand, "read"));
}

#[test]
fn a_row_assignment_drops_every_row_of_the_key_then_adds_the_new_ones() {
    same(
        "snap[w] = current",
        "snap = withoutKeys(snap, w) + w -> current",
    );
}

#[test]
fn an_empty_right_side_clears_the_row() {
    same("snap[w] = none", "snap = withoutKeys(snap, w) + w -> none");
}

#[test]
fn the_right_side_takes_the_relation_s_value_sort() {
    same("mode[w] = Busy", "mode = withoutKeys(mode, w) + w -> Busy");
    same(
        "count[w] = w.count + 1",
        "count = withoutKeys(count, w) + w -> (w.count + 1)",
    );
}

#[test]
fn a_row_assignment_can_sit_in_a_conditional_update() {
    same(
        "if { some current } then { snap[w] = current } else { snap[w] = w }",
        "snap = if { some current } then withoutKeys(snap, w) + w -> current \
         else withoutKeys(snap, w) + w -> w",
    );
}

#[test]
fn two_row_assignments_to_a_set_relation_are_two_writes() {
    let message = error(
        "behavior read(w: Worker, v: Worker) { update { snap[w] = current  snap[v] = current } }",
    );
    assert!(message.contains("read: snap assigned twice"), "{message}");
}

#[test]
fn a_row_assignment_and_a_whole_assignment_are_two_writes() {
    let message = error("behavior read(w: Worker) { update { snap[w] = current  snap = none } }");
    assert!(message.contains("read: snap assigned twice"), "{message}");
    let message = error(
        "behavior read(w: Worker) { update { if { some current } then { snap[w] = current  snap = none } } }",
    );
    assert!(message.contains("duplicate update of snap"), "{message}");
}

#[test]
fn a_row_assignment_needs_a_binary_relation() {
    let message = error("behavior read(w: Worker) { update { current[w] = w } }");
    assert!(
        message.contains("current[…] = … replaces one key's row of a binary relation"),
        "{message}"
    );
}

#[test]
fn a_row_assignment_takes_one_key() {
    let message = error("behavior read(w: Worker, v: Worker) { update { snap[w, v] = current } }");
    assert!(
        message.contains("relations have at most two columns, so a row assignment takes one key"),
        "{message}"
    );
}

#[test]
fn the_key_must_be_exactly_one_value() {
    let message = error("behavior read() { update { snap[current] = current } }");
    assert!(
        message.contains("the key of snap[…] = … must be exactly one value"),
        "{message}"
    );
    // A guard that shows the set has one element is enough.
    parse("behavior read() { guard { one current } update { snap[current] = current } }");
}

#[test]
fn the_right_side_must_fit_the_relation() {
    let message = error("behavior read(w: Worker) { update { mode[w] = current } }");
    assert!(message.contains("Mode"), "{message}");
}

#[test]
fn override_that_could_keep_a_row_is_an_error() {
    let message = error("behavior read(w: Worker) { update { snap = snap ++ w -> current } }");
    assert!(
        message.contains("snap ++ k -> e keeps k's old row when e is empty"),
        "{message}"
    );
    assert!(message.contains("snap[k] = e"), "{message}");
    // The same holds for a relation with at most one value per key.
    let message =
        error("behavior read(w: Worker) { update { mode = mode ++ w -> w.(spare.mode) } }");
    assert!(message.contains("mode ++ k -> e"), "{message}");
}

#[test]
fn override_with_a_value_that_is_never_empty_is_accepted() {
    parse(
        "behavior read(w: Worker, v: Worker) { update {
           snap = snap ++ w -> v
           mode = mode ++ w -> Busy
           count = count ++ w -> (w.count + 1)
         } }",
    );
    // A guard that shows the value nonempty, or a branch that tests it.
    parse(
        "behavior read(w: Worker) { guard { some current } update { snap = snap ++ w -> current } }",
    );
    parse(
        "behavior read(w: Worker) { update {
           snap = if { some current } then snap ++ w -> current else snap
         } }",
    );
    // A conditional whose arms are both nonempty, under the arm's condition.
    parse(
        "behavior read(w: Worker) { update {
           snap = snap ++ w -> (if { some current } then current else Worker)
         } }",
    );
}

#[test]
fn override_with_a_conditional_that_can_be_empty_is_an_error() {
    let message = error(
        "behavior read(w: Worker) { update {
           snap = snap ++ w -> (if { some spare } then current else Worker)
         } }",
    );
    assert!(message.contains("snap ++ k -> e"), "{message}");
    let message = error(
        "behavior read(w: Worker) { update {
           snap = snap ++ w -> (if { some current } then Worker else current)
         } }",
    );
    assert!(message.contains("snap ++ k -> e"), "{message}");
}

#[test]
fn override_with_a_whole_sig_or_enum_is_accepted() {
    // Every scope gives Worker atoms, and an enum always has members.
    parse(
        "behavior read(w: Worker) { update {
           snap = snap ++ w -> Worker
           mode = mode ++ w -> Mode
         } }",
    );
}

#[test]
fn nested_conditionals_are_proved_nonempty_once_per_level() {
    // Each arm is `max` of the next level, whose `else` is a set: proving
    // a level twice would double the work at every level.
    let mut value = "{0, 1}".to_owned();
    for _ in 0..24 {
        value = format!("if {{ some current }} then max({value}) else {{0, 1}}");
    }
    let behaviors =
        format!("behavior read(w: Worker) {{ update {{ count = count ++ w -> ({value}) }} }}");
    let (sender, receiver) = std::sync::mpsc::channel();
    std::thread::Builder::new()
        .stack_size(64 << 20)
        .spawn(move || {
            let _ = sender.send(idealis_syntax::parse(&model(&behaviors)).is_ok());
        })
        .unwrap();
    let parsed = receiver.recv_timeout(std::time::Duration::from_secs(5));
    assert_eq!(
        parsed,
        Ok(true),
        "24 nested conditionals must type check within 5s"
    );
}
