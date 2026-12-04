module Seed {
  var x: int
  var spare: int
  pure val limit = 1
  action init = all { x' = 0, spare' = 7 }
  action step = all { x' = if (x < limit) x + 1 else x, spare' = spare }
  val safe = x <= limit and spare == 7
  val broken = x == 0
}

module Bound {
  import Seed.*
  action start = init
  action advance = step
  val good = safe
  val bad = broken
}

module Main {
  import Bound.*
}
