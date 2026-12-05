module Seed {
  pure val qentry0 = 1
}
module Bound {
  import Seed.*
  var x: int
  action start = x' = qentry0
  action advance = x' = 0
  val good = x == 0 or x == qentry0
  val initialOnly = x == qentry0
}
module Main {
  import Bound.*
  action init = start
  action step = advance
}
