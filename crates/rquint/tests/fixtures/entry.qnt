module Leaf {
  pure val unit = 1
  pure def add(n: int): int = n + unit
}
module Middle {
  import Leaf as L
  pure val one = L::add(0)
}
module Outside {
  const unknown: int
  pure val ignored = unknown
}
module Entry {
  import Middle as M
  import Leaf as Other
  var x: int
  pure val unit = 7
  pure val twice = M::one + M::one
  pure def local(unit: int): int = Other::add(unit) + twice
  action init = x' = 0
  action step = x' = if (x == 0) local(2) else x
  val safe = x == 0 or x == 5
  val broken = x == 0
}
