module Library {
  var hidden: int
  pure def bump(n: int): int = n + 1
  val indirect = hidden == 0
}
module LeafFootprint {
  import Library as Tools
  var visible: int
  action init = visible' = 0
  action step = visible' = Tools::bump(visible) % 2
  val good = visible >= 0
  val bad = visible == 0
  pure def dormant(n: int): int = Tools::bump(n)
}
