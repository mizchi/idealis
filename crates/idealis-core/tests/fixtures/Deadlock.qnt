module Deadlock {
  var x: int
  action init = x' = 0
  action step = all { x < 2, x' = x + 1 }
  val bounded = x <= 2
}
