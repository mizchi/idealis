//! Tables of one value for each key (#455), next to the reference
//! evaluator's answers: those with more than 64 pairs of a key and a value,
//! and those whose rows do not fit in one word.
mod support;

use idealis_model::reference::Outcome;
use support::*;

/// Eight pieces on nine cells: 72 pairs, each written on in one way.
#[test]
fn pieces_stand_on_a_board() {
    for (cell, first, last) in [
        (
            "enum Cell = C1 | C2 | C3 | C4 | C5 | C6 | C7 | C8 | C9",
            "C1",
            "C9",
        ),
        ("entity Cell = 1..9", "1", "9"),
    ] {
        let scope = if cell.starts_with("entity") {
            "scope Int = 0..9"
        } else {
            ""
        };
        for put in [
            "at[p] = c",
            "at = at ++ (p -> c)",
            "at = at + (p -> c)",
            "at = withoutKeys(at, p) + (p -> c)",
            "at = map(q: Piece | if { q = p } then c else q.at)",
        ] {
            let board = agreed(&format!(
                "model Board {{
  enum Piece = P1 | P2 | P3 | P4 | P5 | P6 | P7 | P8
  {cell}
  var at: Piece -> lone Cell
  var seen: set Cell
  init {{ no at, no seen }}
  behavior put(p: Piece, c: Cell) {{
    guard {{ no p.at, no at.c, #at < 2, c in {{{first}, {last}}} }}
    update {{ {put}, seen = union(seen, {{c}}) }}
  }}
  behavior lift(p: Piece) {{ guard {{ some p.at }} update {{ at[p] = none }} }}
  invariant Apart {{ all c: Cell | lone at.c }}
  invariant Seen {{ Piece.at in seen }}
  invariant Few {{ #at < 2 }}
  invariant Both {{ {first} in Piece.at implies {last} not in Piece.at }}
  reachable Swapped {{ P8.at = {first}, P1.at = {last} }}
  transition Kept on put {{ before(at) in after(at) }}
  always reachable Empty {{ no at }}
  {scope}
}}"
            ));
            assert_eq!(outcome(&board, "Apart"), Outcome::Holds);
            assert_eq!(outcome(&board, "Seen"), Outcome::Holds);
            assert_eq!(outcome(&board, "Few"), Outcome::Violated { depth: 2 });
            assert_eq!(outcome(&board, "Both"), Outcome::Violated { depth: 2 });
            assert_eq!(outcome(&board, "Swapped"), Outcome::Reachable { depth: 2 });
            assert_eq!(outcome(&board, "Kept"), Outcome::Holds);
            assert_eq!(outcome(&board, "Empty"), Outcome::Holds);
        }
    }
}

/// A board of six by six, with the cells as keys.
#[test]
fn cells_hold_pieces() {
    for (positions, scope) in [
        ("enum Pos = A | B | C | D | E | F", String::new()),
        ("entity Pos = 1..6", "scope Int = 0..6".to_owned()),
        ("entity Pos = 1..6", "scope Int = 0..40".to_owned()),
    ] {
        let (first, second) = if scope.is_empty() {
            ("A", "B")
        } else {
            ("1", "2")
        };
        let board = agreed(&format!(
            "model Board {{
  {positions}
  enum Piece = Rook | King
  data Cell = {{ x: Pos, y: Pos }}
  var board: Cell -> lone Piece
  init {{ board = {{}} }}
  behavior put(c: Cell, p: Piece) {{ guard {{ no board.p, no c.board, c.y = {first} }} update {{ board[c] = p }} }}
  behavior move(from: Cell, to: Cell) {{
    guard {{ from.board = King, from.x = to.x, to.y = {second}, no to.board }}
    update {{ board = withoutKeys(board, from) + (to -> from.board) }}
  }}
  invariant Once {{ all p: Piece | lone board.p }}
  invariant Count {{ #board < 2 }}
  reachable Corner {{ Cell {{ x: {first}, y: {first} }}.board = King, #board = 2 }}
  {scope}
}}"
        ));
        assert_eq!(outcome(&board, "Once"), Outcome::Holds);
        assert_eq!(outcome(&board, "Count"), Outcome::Violated { depth: 2 });
        assert_eq!(outcome(&board, "Corner"), Outcome::Reachable { depth: 2 });
    }
}

/// Every form in which a table of 81 pairs is read or written.
#[test]
fn a_table_of_many_pairs_is_read_in_every_form() {
    let claims = [
        "all n: Node | n.next != n",
        "next != old",
        "next in old",
        "old in next",
        "#keys(next) = 9",
        "#next.{N1, N2} < 2",
        "{N1, N2}.next != {N3, N4}",
        "N9.next = N1",
        "some n: Node | n.next.next = n",
        "no next.N5",
        "one next.N5",
        "lone keys(next)",
        "withoutKeys(next, N1) = withoutKeys(old, N1)",
        "next ++ (N1 -> N3) = old ++ (N1 -> N3)",
        "next - old = {}",
        "next & old = {}",
        "if { N1.next = N3 } then no N2.next else some N2.next",
        "Node.next = Node",
        "N1.next in N2.next",
        "next = map(n: Node | n.next)",
    ];
    for write in [
        "next[a] = b",
        "next[a] = none",
        "next = if { some a.next, some b.next } then next ++ (a -> b.next + b -> a.next) else next",
        "next = next - (a -> b)",
        "next = next & old",
        "next = if { a = b } then {} else (next ++ (a -> b))",
        "next = {a, b} -> a.next.next",
        "next = map(n: Node | if { n in {a, b} } then a else n.next)",
        "next = {a, b} -> {b}",
    ] {
        agreed_on(
            &format!(
                "model Ring {{
  enum Node = N1 | N2 | N3 | N4 | N5 | N6 | N7 | N8 | N9
  rel old: Node -> lone Node
  var next: Node -> lone Node
  var steps: one Turn
  enum Turn = One | Two | Done
  fact {{ old = map(n: Node | if {{ n = N9 }} then N1 else if {{ n = N1 }} then N2 else N3) }}
  init {{ next = old, steps = One }}
  behavior link(a: Node, b: Node) {{
    guard {{ steps != Done, a in {{N1, N2, N3}}, b in {{N3, N9}} }}
    update {{ {write}, steps = if {{ steps = One }} then Two else Done }}
  }}
  {}
}}",
                invariants(&claims)
            ),
            is_varied,
        );
    }
}

/// Twenty prices up to 100: nine of them fit in a word.
#[test]
fn a_table_of_integers_takes_several_words() {
    for (sale, twice) in [
        ("price[s] = s.price / 2", "price[a] = 50 price[b] = 25"),
        (
            "price = price ++ (s -> (s.price / 2))",
            "price = price ++ ({a} -> 50 + {b} -> 25)",
        ),
        (
            "price = map(t: Slot | if { t = s } then t.price / 2 else t.price)",
            "price = withoutKeys(price, {a, b}) + (a -> 50) + (b -> 25)",
        ),
    ] {
        let shop = agreed(&format!(
            "model Shop {{
  entity Slot = 1..20
  var price: Slot -> one Nat
  var old: Slot -> one Nat
  var sales: one Nat
  init {{ all s: Slot | s.price = 100, old = Slot -> 100, sales = 0 }}
  behavior sale(s: Slot) {{
    guard {{ s in {{1, 9, 10, 20}}, sales < 3, s.price >= 50 }}
    update {{ {sale}, old = price, sales = sales + 1 }}
  }}
  behavior swap(a: Slot, b: Slot) {{
    guard {{ a = 2, b = 19, sales = 0 }}
    update {{ {twice}, sales = 3 }}
  }}
  invariant Fair {{ all s: Slot | s.price >= 25 }}
  invariant Whole {{ #price = 20, keys(price) = Slot }}
  invariant Same {{ price = old }}
  invariant Most {{ #price.100 >= 18 }}
  invariant Total {{ sum(s: Slot | s.price) >= 1850 }}
  invariant Lower {{ price in old implies price = old }}
  invariant Last {{ 20.price + 1.price > 100 }}
  reachable Both {{ 1.price = 50, 20.price = 25 }}
  reachable Swapped {{ 2.price = 50, 19.price = 25, {{1, 20}}.price = {{100}} }}
  transition Falls on sale {{ all t: Slot | after(t.price) <= before(t.price) }}
  transition One on sale {{ #(before(price) - after(price)) = 1 }}
  scope Int = 0..100
}}"
        ));
        assert_eq!(outcome(&shop, "Fair"), Outcome::Holds);
        assert_eq!(outcome(&shop, "Whole"), Outcome::Holds);
        assert_eq!(outcome(&shop, "Most"), Outcome::Violated { depth: 3 });
        assert_eq!(outcome(&shop, "Both"), Outcome::Reachable { depth: 3 });
        assert_eq!(outcome(&shop, "Swapped"), Outcome::Reachable { depth: 1 });
        assert_eq!(outcome(&shop, "One"), Outcome::Holds);
    }
}

/// Two integers from 0 to 100 for each unit: four units fit in a word.
#[test]
fn a_table_of_records_takes_several_words() {
    let battle = agreed(
        "model Battle {
  enum Unit = A | B | C | D | E | F | G
  data Stats = { hp: Nat, attack: Nat }
  rel base: Unit -> one Stats
  fact { base = map(u: Unit | Stats { hp: if { u = G } then 60 else 90, attack: if { u = A } then 100 else 30 }) }
  var stats: Unit -> one Stats
  var turn: one Unit
  init { stats = base, turn = A }
  behavior hit(by: Unit, to: Unit) {
    guard { by != to, by = turn, by.stats.hp > 0, to in {B, G} }
    update {
      stats[to] = Stats { hp: max({0, to.stats.hp - by.stats.attack}), attack: to.stats.attack }
      turn = if { to = B } then G else F
    }
  }
  behavior rest(u: Unit) { guard { u.stats != u.base, turn = F } update { stats = stats ++ (u -> u.base) } }
  invariant Standing { all u: Unit | u.stats.hp > 0 }
  invariant Known { all u: Unit | u.stats.attack = u.base.attack }
  invariant Kinds { #Unit.stats <= 4 }
  invariant Rest { withoutKeys(stats, {B, G}) = withoutKeys(base, {B, G}) }
  reachable Fallen { G.stats.hp = 0, B.stats.hp = 0 }
  always reachable Whole { stats = base or turn != F }
  scope Int = 0..100
}",
    );
    assert_eq!(outcome(&battle, "Standing"), Outcome::Violated { depth: 1 });
    assert_eq!(outcome(&battle, "Known"), Outcome::Holds);
    assert_eq!(outcome(&battle, "Rest"), Outcome::Holds);
}

/// A row that no digit holds, a key outside its sort and a value outside the
/// scope, in the words before and after the rows that change.
#[test]
fn a_step_leaves_the_declarations_or_the_scope() {
    for write in [
        "level = level + (k -> 7)",
        "level = level - (k -> k.level)",
        "level = withoutKeys(level, k)",
        "level[k] = 101",
        "level = map(i: Key | if { i = k } then i.level * 60 else i.level)",
        "level = {1, 20} -> (k.level + 99)",
        "level = level ++ ((k + 1) -> 5)",
        "level = level ++ ((k + 1) -> 5 + 1 -> 101)",
    ] {
        let source = format!(
            "model Steps {{
  entity Key = 1..20
  var level: Key -> one Nat
  var other: Key -> lone Nat
  init {{ all k: Key | k.level = 2, no other }}
  behavior step(k: Key) {{
    guard {{ k in {{1, 20}}, #other < 1 }}
    update {{ {write}, other[k] = k.level }}
  }}
  invariant Low {{ all k: Key | k.level < 100 }}
  invariant None {{ no other }}
  invariant Edge {{ no 20.other }}
  scope Int = 0..100
}}"
        );
        agreed(&source);
    }
}

/// The values of a crowded table are of each kind that has atoms.
#[test]
fn a_crowded_table_holds_values_of_each_kind() {
    let kinds = [
        (
            "variant Job = Idle | Busy(Hand)",
            "Job",
            "Idle()",
            "Busy(h)",
            "is(k.table, Busy)",
            "Hand",
        ),
        (
            "data Pair = { a: Hand, b: Flag }\n  enum Flag = Up | Down",
            "Pair",
            "Pair { a: H1, b: Up }",
            "Pair { a: h, b: if { k.table.a = h } then Down else Up }",
            "k.table.b = Down",
            "Hand",
        ),
        (
            "sequence Queue = Hand, max = 1",
            "Queue",
            "Queue[]",
            "append(k.table, h)",
            "len(k.table) = 1",
            "Hand",
        ),
        (
            "entity Tile = 1..8",
            "Tile",
            "1",
            "k.table + 3",
            "k.table = 7",
            "Hand",
        ),
        (
            "rel none1: lone Hand\n  fact { no none1 }",
            "Hand",
            "H1",
            "h",
            "k.table != H1",
            "Hand",
        ),
    ];
    for (declared, value, first, next, claim, param) in kinds {
        for mult in ["one", "lone"] {
            // Some forms read a row of a `one` table only.
            let other = format!("k.table != {first}");
            let (claim, next) = match mult {
                "one" => (claim, next.to_owned()),
                _ => (
                    &*other,
                    (next.replace("append(k.table, h)", "Queue[h]"))
                        .replace("k.table + 3", "if { some k.table } then k.table + 3 else 1"),
                ),
            };
            let source = format!(
                "model Crowd {{
  enum Key = PA | PB | PC | PD | PE | PF | PG | PH | PI | PJ | PK | PL
  enum Hand = H1 | H2 | H3 | H4 | H5 | H6
  {declared}
  var table: Key -> {mult} {value}
  var used: set {value}
  var steps: one Turn
  enum Turn = One | Two | Done
  init {{ table = Key -> {first}, no used, steps = One }}
  behavior place(k: Key, h: {param}) {{
    guard {{ k in {{PA, PL}}, h in {{H2, H5}}, steps != Done }}
    update {{ table[k] = {next}, used = Key.table, steps = if {{ steps = One }} then Two else Done }}
  }}
  invariant Claim0 {{ all k: Key | not ({claim}) }}
  invariant Claim1 {{ #Key.table < 3 }}
  invariant Claim2 {{ Key.table in used or no used }}
  invariant Claim3 {{ PA.table != PL.table or PA.table = PB.table }}
  invariant Claim4 {{ all v: used | some table.v }}
  invariant Claim5 {{ #table.({first}) > 10 }}
  scope Int = 0..8
}}"
            );
            agreed(&source);
        }
    }
}

/// A first value that is computed, fixed row by row, or left open.
#[test]
fn a_wide_table_takes_its_first_value_in_each_way() {
    for init in [
        "all k: Key | k.level = 3",
        "level = base",
        "level = map(k: Key | k.base + 1)",
        "all k: Key | k.level = k.base * 2",
        "1.level in {4, 5}, all k: 2..12 | k.level = k",
        "level = Key -> 200",
        "level = {}",
    ] {
        agreed(&format!(
            "model Start {{
  entity Key = 1..12
  rel base: Key -> one Nat
  fact {{ all k: Key | k.base = 100 - k }}
  var level: Key -> one Nat
  init {{ {init} }}
  behavior up(k: Key) {{ guard {{ k in {{1, 12}}, k.level < 6 }} update {{ level[k] = k.level + 1 }} }}
  invariant Low {{ all k: Key | k.level < 6 }}
  invariant Base {{ all k: Key | k.base + k = 100 }}
  scope Int = 0..200
}}"
        ));
    }
}

/// A refusal names the relation that needs more than a word.
#[test]
fn what_needs_a_bit_for_each_pair_is_refused_by_name() {
    let refusal = |declared: &str, claim: &str| {
        let source = format!(
            "model Map {{
  enum City = A | B | C | D | E | F | G | H | I
  {declared}
  init {{ road = {{}} }}
  behavior build(from: City, to: City) {{ guard {{ from != to }} update {{ road[from] = to }} }}
  invariant Claim {{ {claim} }}
}}"
        );
        let refused = rprob::analyze_safety(&parse(&source), STATES).err();
        refused.map(|error| error.to_string())
    };
    let pairs = "binary expressions require more than 64 distinct ordered pairs";
    assert_eq!(
        refusal("var road: City -> set City", "#road < 10"),
        Some(format!("road: {pairs}"))
    );
    let whole = "road is read as a whole relation where rprob needs a bit for each pair of a \
                 key and a value, and the pairs outnumber the 64 bits of a word";
    let table = "var road: City -> lone City";
    assert_eq!(
        refusal(table, "A not in A.closure(road)"),
        Some(whole.to_owned())
    );
    assert_eq!(refusal(table, "A.road != A"), None);
}

/// A crowded table does not keep a small relation from its pairs.
#[test]
fn a_small_relation_beside_a_crowded_table_is_read_as_pairs() {
    let source = "model Tree {
  enum Node = Base | Left | Right | Top
  enum Item = I1 | I2 | I3 | I4 | I5 | I6 | I7 | I8 | I9 | I10 | I11 | I12
  enum Box = B1 | B2 | B3 | B4 | B5 | B6
  var parent: Node -> lone Node
  var place: Item -> lone Box
  init { parent = Left -> Base, no place }
  behavior hang(child: Node, under: Node) {
    guard { no child.parent, under not in child, child not in under.closure(parent) }
    update { parent[child] = under }
  }
  behavior put(item: Item, box: Box) { guard { no place, item in {I1, I12} } update { place[item] = box } }
  invariant Tree { all n: Node | n not in n.closure(parent) }
  invariant Flat { all n: Node | no n.parent.parent }
  invariant Shallow { no parent.parent.parent }
  invariant Placed { #place.B6 = 0 }
}";
    let tree = agreed(source);
    assert_eq!(outcome(&tree, "Tree"), Outcome::Holds);
    assert_eq!(outcome(&tree, "Flat"), Outcome::Violated { depth: 1 });
    assert_eq!(outcome(&tree, "Placed"), Outcome::Violated { depth: 1 });
}

/// `+` may give a key two values, and no row of a word holds both.
#[test]
fn a_read_of_two_values_is_no_row() {
    let source = "model Two {
  enum Item = I1 | I2 | I3 | I4 | I5 | I6 | I7 | I8 | I9 | I10 | I11 | I12
  enum Box = B1 | B2 | B3 | B4 | B5 | B6
  enum Hand = L | R
  var place: Item -> lone Box
  var held: Hand -> lone Box
  init { no place, held = L -> B1 }
  behavior put(item: Item, box: Box) { guard { no place, item in {I1, I12} } update { place[item] = box } }
  behavior take(box: Box) { guard { box in {B1, B2}, R not in keys(held) } update { held = held + (R -> box) } }
  invariant Same { held = map(h: Hand | h.(held + (R -> B2))) }
  invariant Empty { map(h: Hand | h.(held + (L -> B2))) != held }
  invariant Both { #L.(held + (L -> B2)) = 2 }
}";
    let two = agreed(source);
    assert_eq!(outcome(&two, "Both"), Outcome::Holds);
}
