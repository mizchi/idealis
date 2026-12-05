module Source {
  var hidden: int
  pure def keep(n: int): int = n
  val readsHidden = hidden == 0
  val indirect = readsHidden
}
module DormantRead {
  import Source as E
  var x: int
  action init = x' = 0
  action step = x' = E::keep(x)
  val safe = x == 0
  def unused(n: int): bool = n == x or E::indirect
}
