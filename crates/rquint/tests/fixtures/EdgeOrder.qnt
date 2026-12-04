module Mask {
  var x: bool
  val check = x
}
module Pure { pure val check = true }
module EdgeOrder {
  import Pure as Mask
  import Mask as Skipped
  var y: int
  val dead = Skipped::check
  action init = y' = 0
  action step = y' = y
  val safe = y == 0
}
