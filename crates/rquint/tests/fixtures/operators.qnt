module Operators {
  pure def successor(n: int): int = n + 1
  var x: int
  action init = x' = 1
  action step = x' = x
  val safe = Set(x).map(successor) == Set(2)
  val broken = Set(x).map(successor) == Set(3)
}
