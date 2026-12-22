module Arithmetic {
  type Count = int
  var hidden: int
  pure def bump(n: Count): Count = n + 1
  val indirect = hidden == 0
}

module Relay {
  import Arithmetic as Tools
  import Arithmetic.Count
  val skipped = Tools::indirect
  pure def raised(n: Count): Count = Tools::bump(n)
}

module DormantRelay {
  import Arithmetic as Tools
  import Arithmetic.Count
  import Relay as Via
  var visible: Count
  action init = visible' = 0
  action step = visible' = Via::raised(visible) % 2
  val safe = Tools::bump(visible) <= 2
  val broken = visible == 0
}
