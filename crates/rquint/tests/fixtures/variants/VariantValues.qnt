module VariantValues {
  type Item =
    Count(int) | Flag(bool) | Empty | Also(int) | A_B(int) | AB(int) | Void | tag(int) | value(int)
  type Wrapped = Box(Item) | Plain(bool)

  pure val valueOffset = 4
  var phase: int
  var items: Set[Item]

  pure def advance(n: int): int = if (n < 2) n + 1 else n
  pure def itemsAt(n: int): Set[Item] =
    if (n == 0) Set(Count(0), Also(0))
    else Set(Count(n), Flag(true), Count(1 - 1 + n), Count(0), Flag(true),
             Also(n), Empty, Empty, A_B(n), AB(n), Void, tag(n), value(n))

  action init = all { phase' = 0, items' = itemsAt(0) }
  action step = all { phase' = advance(phase), items' = itemsAt(advance(phase)) }

  pure def nestedScore(box: Wrapped, value: int): int = match box {
    | Box(tag) => match tag {
      | Count(value) => value + valueOffset
      | Flag(value) => if (value) 20 else 21
      | Empty => 30
      | _ => value
    }
    | Plain(tag) => if (tag) value + 1 else value
  }

  pure def ignore(entryValue: Item, tag: int): int = match entryValue { | _ => tag }

  val collectionSafe = and {
    items == itemsAt(phase),
    items.contains(Count(phase)),
    items.contains(Also(phase)),
    Count(phase) != Also(phase),
    if (phase == 0) items.size() == 2 else and {
      items.contains(Empty),
      items.size() == 10,
      items.contains(Flag(true)),
      not(items.contains(Flag(false))),
      Count(phase) != Flag(true),
      Count(phase) != Count(0),
      Empty != Void,
      A_B(phase) != AB(phase),
      tag(phase) != value(phase),
    },
  }

  val nestedSafe = and {
    Set(Box(Count(phase)), Plain(true), Box(Flag(true)), Box(Count(phase + 0))).size() == 3,
    Box(Count(phase)) != Box(Flag(true)),
    Set({ value: Box(Count(phase)) }, { value: Box(Flag(true)) },
        { value: Box(Count(phase + 0)) }).size() == 2,
    List(Box(Count(phase)), Box(Flag(true))) != List(Box(Flag(true)), Box(Count(phase))),
    Set(Count(phase), Flag(true)).mapBy(entryValue => nestedScore(Box(entryValue), 17)).get(Count(phase)) ==
      phase + valueOffset,
    nestedScore(Box(Count(phase)), 17) == phase + valueOffset,
    nestedScore(Box(Flag(true)), 17) == 20,
    nestedScore(Box(Empty), 17) == 30,
    nestedScore(Box(value(phase)), 17) == 17,
    nestedScore(Plain(true), 17) == 18,
    ignore(Count(phase), phase) == phase,
    ignore(Flag(true), phase) == phase,
  }

  val broken = not(items.contains(Count(2)))

  pure def controlAt(n: int): Set[Item] = Set(Count(n), Also(n), Count(n + 0))
  action controlInit = all { phase' = 0, items' = controlAt(0) }
  action controlStep = all { phase' = advance(phase), items' = controlAt(advance(phase)) }
  val minimalMixedSafe = if (phase == 0) true else Set(Count(phase), Flag(true)).size() == 2
  val controlSafe = items == controlAt(phase) and items.size() == 2
}
