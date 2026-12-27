//! Expressions that read a table of more than 64 pairs as a relation (#458),
//! next to the reference evaluator's answers: closures, compositions and the
//! set operations on them.
mod support;

use idealis_model::reference::Outcome;
use support::*;

const NODES: &str = "enum Node = N1 | N2 | N3 | N4 | N5 | N6 | N7 | N8 | N9";

/// Two of nine nodes are hung under others: 81 pairs.
fn tree(guard: &str, update: &str, claims: &[&str]) -> String {
    format!(
        "model Tree {{
  {NODES}
  var parent: Node -> lone Node
  init {{ parent = N2 -> N1 + N9 -> N2 }}
  behavior hang(child: Node, under: Node) {{
    guard {{ child in {{N1, N3, N8}}, under in {{N3, N9}}, {guard} }}
    update {{ {update} }}
  }}
  {}
  reachable Deep {{ some N8.parent.parent.parent.parent }}
}}",
        invariants(claims)
    )
}

#[test]
fn a_node_is_never_hung_under_itself() {
    for guard in [
        "child != under, no child.parent, child not in under.closure(parent)",
        "no child.parent, child not in reachableFrom(under, parent)",
        "no child.parent, child not in under, under not in closure(parent).child",
        "no child.parent, child != under, (under -> child) not in closure(parent)",
        "no child.parent, no n: Node | n in child and n in reachableFrom(under, parent)",
    ] {
        let tree = agreed(&tree(
            &guard
                .replace("no n: Node | n in child and", "all n: child | not (")
                .replace(
                    "not ( n in reachableFrom(under, parent)",
                    "n not in reachableFrom(under, parent)",
                ),
            "parent[child] = under",
            &[
                "all n: Node | n not in n.closure(parent)",
                "all n: Node | n.closure(parent) != N1 or n = N2",
                "#closure(parent) < 9",
                "reachableFrom(N8, parent) = {N8} or N1 in reachableFrom(N8, parent)",
            ],
        ));
        assert_eq!(outcome(&tree, "Claim0"), Outcome::Holds);
        assert_eq!(outcome(&tree, "Deep"), Outcome::Reachable { depth: 2 });
    }
}

#[test]
fn a_table_is_read_as_a_relation_in_every_form() {
    let claims = [
        "no parent.parent.parent",
        "some parent.parent",
        "one parent.parent",
        "lone closure(parent) - parent",
        "#(parent.parent) < 2",
        "#(closure(parent) + (N5 -> N5)) != 6",
        "N9.(parent.parent) = N1",
        "{N8, N9}.(parent.parent) in {N1, N2}",
        "(parent.parent).N1 = N9",
        "closure(parent).{N1, N2} = {N2, N9}",
        "(parent.parent).parent = parent.(parent.parent)",
        "closure(parent) = closure(parent.parent + parent)",
        "closure(parent) != parent + parent.parent",
        "parent.parent in closure(parent)",
        "closure(parent) not in parent",
        "parent.parent = N9 -> N1",
        "keys(parent.parent) = keys(parent) - N2",
        "keys(closure(parent)) = keys(parent)",
        "parent & parent.parent = {}",
        "no closure(parent) & map(n: Node | n)",
        "closure(parent) - parent = parent.parent",
        "closure(parent ++ (N1 -> N9)) != closure(parent)",
        "N1 not in N1.closure(parent + (N1 -> N9))",
        "N1 in N1.closure(parent + ({N1, N3} -> {N9, N5}))",
        "withoutKeys(closure(parent), {N9, N1}) = parent & (Node -> N1) - (N9 -> Node)",
        "(if { some N8.parent } then closure(parent) else parent) in parent",
        "map(n: Node | n.closure(parent)) = closure(parent)",
        "map(n: keys(parent) | n.parent.parent) = parent.parent",
        "map(n: Node | n.parent) = parent",
        "reachableFrom(none, parent) = none",
        "reachableFrom({N5, N9}, parent) = {N1, N2, N5, N9}",
        "reachableFrom(N9, parent.parent) = {N1, N9}",
        "reachableFrom(N9, parent & (Node -> N2)) = {N9, N2}",
        "all n: N9.closure(parent) | n in {N1, N2}",
        "#select(n: Node | n in N9.(parent.parent)) = 1",
        "N8.(parent + (N8 -> N5)) = N5",
        "Node.(parent.parent) = Node.parent.parent",
    ];
    for update in [
        "parent[child] = under",
        "parent = parent ++ (child -> under)",
        "parent = parent - (child -> Node) + (child -> under)",
        "parent = map(n: Node | if { n = child } then under.parent else n.parent.parent)",
        "parent = parent.parent",
        "parent = closure(parent)",
        "parent = parent + (child -> under) & (Node -> {N3, N1})",
        "parent = (parent ++ (child -> under)).(parent + (N1 -> N1))",
    ] {
        agreed(&tree("#parent < 4, child != under", update, &claims));
    }
}

/// The transitions read the relation before and after a step.
#[test]
fn a_step_is_seen_in_the_closures_around_it() {
    let source = tree(
        "no child.parent, child not in reachableFrom(under, parent)",
        "parent[child] = under",
        &["no N1.closure(parent)"],
    )
    .replace(
        "  reachable Deep",
        "  transition Grows on hang { before(closure(parent)) in after(closure(parent)) }
  transition Adds on hang { #(after(closure(parent)) - before(closure(parent))) = 1 }
  transition Links on hang { no before(parent).after(parent) }
  always reachable Root { some n: Node | reachableFrom(Node, parent).closure(parent) = n }
  reachable Deep",
    );
    let tree = agreed(&source);
    assert_eq!(outcome(&tree, "Grows"), Outcome::Holds);
}

/// Tables are followed through other relations: a small table, and sets of
/// few pairs, which keep a bit for each pair.
#[test]
fn a_table_is_composed_with_other_relations() {
    for (claims, update) in [
        (
            [
                "Up.(goal.next) = C2",
                "goal.next != Up -> C2",
                "#(marks.next) < 2",
                "marks.next in marks",
                "marks.closure(next) = marks + marks.next",
                "goal.kind = Up -> Even",
                "(goal.kind).Even = Up",
                "next.kind = kind",
                "closure(next).kind != map(c: Cell | Odd)",
                "Flag.(marks + goal) = Flag.marks + Flag.goal",
                "keys(marks.next.kind) = Flag",
                "goal in marks",
                "seen = marks.kind",
            ],
            "goal[f] = c, marks = union(marks, {f -> c})",
        ),
        (
            [
                "goal = marks",
                "marks = goal.next",
                "marks in goal.closure(next)",
                "seen = goal.next.kind",
                "no seen & goal.kind",
                "#seen < 3",
                "Up in seen.Odd",
                "Down.seen in {Odd}",
                "kind.Odd = Up.goal",
                "seen.Even = marks.C2",
                "lone marks.next & goal",
                "goal.next.next = Up -> C3",
                "next.next.next != next",
            ],
            "goal[f] = c, marks = goal.closure(next), seen = marks.kind",
        ),
    ] {
        agreed(&format!(
            "model Trail {{
  enum Cell = C1 | C2 | C3 | C4 | C5 | C6 | C7 | C8 | C9
  enum Flag = Down | Up
  enum Kind = Even | Odd
  rel next: Cell -> lone Cell
  rel kind: Cell -> one Kind
  fact {{ next = C1 -> C2 + C2 -> C3 + C3 -> C4 + C4 -> C5 + C5 -> C6 + C6 -> C7 + C8 -> C9 }}
  fact {{ kind = map(c: Cell | if {{ c in {{C1, C3, C5}} }} then Odd else Even) }}
  var goal: Flag -> lone Cell
  var marks: Flag -> set Cell
  var seen: Flag -> set Kind
  init {{ goal = Up -> C1, no marks, no seen }}
  behavior step(f: Flag, c: Cell) {{
    guard {{ c in f.goal.next + C8, #marks < 3 }}
    update {{ {update}{} }}
  }}
  {}
}}",
            if update.contains("seen =") {
                ""
            } else {
                ", seen = union(seen, {f -> c.kind})"
            },
            invariants(&claims)
        ));
    }
}

/// The ends of the edges are ranges, one inside the other, and the integers
/// of the scope outnumber the atoms or do not.
#[test]
fn a_chain_of_numbers_is_followed() {
    for scope in ["0..12", "0..100"] {
        for (to, first) in [("Node", "{}"), ("Inner", "2 -> 3")] {
            // The roots have the sort of what they lead to.
            let reach = |from: &str| match to {
                "Node" => format!("reachableFrom({from}, next)"),
                _ => format!("union({from}.closure(next), {from})"),
            };
            agreed(&format!(
                "model Chain {{
  entity Node = 1..12
  entity Inner = 2..11
  var next: Node -> lone {to}
  var steps: one Nat
  init {{ next = {first}, steps = 0 }}
  behavior link(from: Node, to: {to}) {{
    guard {{ steps < 2, from in {{1, 3, 5}}, to in {{3, 5}}, from not in {} }}
    update {{ next[from] = to, steps = steps + 1 }}
  }}
  behavior cut(from: Node) {{ guard {{ steps < 2, some from.next }} update {{ next = withoutKeys(next, union(from.closure(next), from)), steps = steps + 1 }} }}
  invariant Acyclic {{ all n: Node | n not in n.closure(next) }}
  invariant Short {{ no next.next }}
  invariant Reach {{ all n: Node | n > 3 or sum(m: {} | m) < 9 }}
  invariant Count {{ #closure(next) <= steps }}
  invariant Ends {{ 1.closure(next) in {{3}} }}
  invariant Added {{ 1 not in 3.((3 -> 1) + next) }}
  invariant Fixed {{ some n: Node | n.next.(5 -> 1) = 1 or (3 -> 1).(n.next) = 3 }}
  reachable Three {{ 5 in 1.(next.next) }}
  scope Int = {scope}
}}",
                reach("to"),
                reach("n"),
            ));
        }
    }
}

/// Fields of the records in a table, read for all keys at once.
#[test]
fn fields_of_a_table_are_a_relation() {
    agreed(
        "model Squad {
  enum Unit = U1 | U2 | U3 | U4 | U5 | U6 | U7 | U8
  enum Side = Red | Blue | Gray
  data Post = { side: Side, row: Side }
  var post: Unit -> one Post
  var side: Unit -> lone Side
  init { post = map(u: Unit | Post { side: Red, row: Gray }), side = Unit -> Red }
  behavior turn(u: Unit, s: Side) {
    guard { u in {U1, U8}, #Unit.post < 3 }
    update { post[u] = Post { side: s, row: u.post.side }, side = post.side ++ (u -> s) }
  }
  invariant Same { post.side = side }
  invariant Some { #post.side = 8 }
  invariant Rows { (post.row).Red = U1 }
  invariant Late { side in post.side + post.row }
}",
    );
}

/// A relation of sets has a bit for each pair of its declaration, and what
/// it is given may have others.
#[test]
fn a_relation_of_sets_takes_pairs_outside_its_declaration() {
    for (to, part) in [
        ("Inner", Outcome::Holds),
        ("Node", Outcome::Violated { depth: 2 }),
    ] {
        let near = agreed(&format!(
            "model Near {{
  entity Node = 1..9
  entity Inner = 1..3
  var next: Node -> lone Node
  var near: Inner -> set {to}
  init {{ next = {{}}, no near }}
  behavior link(from: Node, to: Node) {{
    guard {{ from != to, #next < 2, from in {{1, 4}}, to in {{2, 4}} }}
    update {{ next[from] = to }}
  }}
  behavior note() {{ update {{ near = closure(next) }} }}
  behavior every() {{ guard {{ no next }} update {{ near = Inner -> Inner }} }}
  invariant Few {{ #near < 3 }}
  invariant Whole {{ near != Node -> Node }}
  invariant Part {{ near in Node -> Inner }}
  scope Int = 0..9
}}"
        ));
        assert_eq!(outcome(&near, "Part"), part, "{to}");
    }
}

/// `x.(r.s)` is `(x.r).s`, also where the values of `s` have no atoms.
#[test]
fn numbers_are_read_through_another_table() {
    agreed(
        "model Fight {
  enum Unit = U1 | U2 | U3 | U4 | U5 | U6 | U7 | U8 | U9
  data Stat = { hp: Nat, lv: Nat }
  var target: Unit -> lone Unit
  var hp: Unit -> one Nat
  var stat: Unit -> lone Stat
  init { target = U1 -> U2, hp = Unit -> 90, stat = U2 -> Stat { hp: 90, lv: 2 } }
  behavior aim(u: Unit, v: Unit) {
    guard { u in {U1, U3}, v in {U2, U9}, #target < 3 }
    update { target[u] = v }
  }
  behavior hit(u: Unit) {
    guard { some u.target, all n: u.(target.hp) | n > 50 }
    update { hp = map(v: Unit | if { v in u.target } then v.hp - 30 else v.hp) }
  }
  invariant Same { all u: Unit | u.(target.hp) = u.target.hp }
  invariant Full { U1.(target.hp) = 90 }
  invariant Hurt { 60 not in Unit.(target.(target.hp)) and 60 not in U3.((target.target).hp) }
  invariant Level { U1.(target.stat) in Stat { hp: 90, lv: 2 } }
  transition Falls on hit { before(Unit.(target.hp)) != Unit.after(target.hp) }
  reachable Both { #Unit.(target.hp) = 2 }
  reachable Later { some u: Unit | #u.(target.hp) = 1 and u.target = U9 }
  scope Int = 0..90
}",
    );
}

/// As a whole relation, `r.s` has no row for such values, and the refusal
/// says how to read it.
#[test]
fn a_whole_relation_to_numbers_is_refused_with_another_way() {
    for (claim, name) in [
        ("target.hp = hp", "hp"),
        ("no target.hp", "hp"),
        ("#(target.hp) < 3", "hp"),
        ("keys(target.hp) = U1", "hp"),
        ("(target.hp).90 = U1", "hp"),
        ("some target.(target.stat)", "stat"),
        ("(target.stat).(Stat { hp: 90, lv: 2 }) = U1", "stat"),
    ] {
        let source = format!(
            "model Fight {{
  enum Unit = U1 | U2 | U3 | U4 | U5 | U6 | U7 | U8 | U9
  data Stat = {{ hp: Nat, lv: Nat }}
  var target: Unit -> lone Unit
  var hp: Unit -> one Nat
  var stat: Unit -> lone Stat
  init {{ target = U1 -> U2, hp = Unit -> 90, no stat }}
  behavior aim(u: Unit, v: Unit) {{ guard {{ #target < 2 }} update {{ target[u] = v }} }}
  invariant Claim {{ {claim} }}
  scope Int = 0..90
}}"
        );
        let refused = rprob::analyze_safety(&parse(&source), STATES).err();
        assert_eq!(
            refused.map(|error| error.to_string()),
            Some(format!(
                "Claim: the values of {name} are numbered, so a relation joined with {name} is read \
                 only from some keys: x.r.{name} instead of r.{name}"
            )),
            "{claim}"
        );
    }
}
