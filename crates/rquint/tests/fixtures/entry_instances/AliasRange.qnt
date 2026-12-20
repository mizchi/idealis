module Grid {
  type Index = int
  const DIGITS: Set[Index]
  var x: int
  action init = x' = 0
  action step = nondet i = DIGITS.oneOf() x' = i
  val safe = x == 0 or DIGITS.contains(x)
  val broken = x != 2
}
module AliasRange {
  import Grid(DIGITS = Set(2, 1, 2)).*
}
