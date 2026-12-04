module Base {
  var x: int
  val saved = x
}
module Unused {
  import Base as B
  var y: int
  val dead = B::saved
  action init = y' = 0
  action step = y' = y
  val safe = y == 0
}
