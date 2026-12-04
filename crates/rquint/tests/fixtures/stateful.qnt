module Slot {
  var x: int
  action setTo(n: int): bool = x' = n
  action shared = setTo(1)
  action either = any { shared, shared }
  action init = any { either, either }
  action stay = x' = x
  val one = x == 1
}
module Stateful {
  import Slot as Left
  var y: int
  action init = all { Left::init, y' = 2 }
  action step = any {
    all { Left::setTo(3), y' = y },
    all { Left::init, y' = 2 },
  }
  val safe = y == 2 and (Left::one or Left::x == 3)
  val broken = Left::one
}
