module Proto {
  const ITEMS: Set[int]
  var x: int
  action init = x' = 0
  action step = nondet i = ITEMS.oneOf() x' = i
  val safe = x == 0 or ITEMS.contains(x)
  val broken = x != 2
}

module SetOverride {
  import Proto(ITEMS = Set(1, 2)).*
}
