module Library {
  var hidden: int
  pure def bump(n: int): int = n + 1
  val indirect = hidden == 0
}
module FootprintNameCollision {
  import Library as Tools
  var visible: int
  action init = visible' = 0
  action step = visible' = Tools::bump(visible) % 2
  val good = visible >= 0
  pure val Tools_bump = Tools::bump(11)
}
