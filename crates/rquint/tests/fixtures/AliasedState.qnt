module Slot {
  var x: int
  action setTo(n: int): bool = x' = n
}
module SameName {
  import Slot as Slot
}
module AliasedState {
  import Slot as Left
  import Slot as Right
  action start(left: bool): bool = if (left) Left::setTo(1) else Right::setTo(2)
  action init = start(true)
  action other = start(false)
  action step = Right::setTo(2)
  val safe = Left::x == 1 and Right::x == 2
}
