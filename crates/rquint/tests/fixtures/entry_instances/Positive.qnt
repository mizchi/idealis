module Helper {
  pure def twice(v: int): int = v + v
}
module Proto {
  import Helper as H
  type Choice = int
  const limit: int
  const flag: bool
  const label: str
  var slot: Choice
  pure def echo(limit: int): int = limit
  pure def amount(bias: int): int = H::twice(limit) + echo(bias)
  action setup = slot' = limit
  action update = slot' = if (flag) amount(1) else limit
  val valid = label == "ready" and slot.in(Set(limit, amount(1)))
}
module Positive {
  import Proto(limit = 3, flag = true, label = "ready").*
  action init = setup
  action step = update
  val safe = valid and annotated == 3 and limit == 3 and flag and label == "ready" and slot.in(Set(3, 7))
  val broken = slot == limit
  val annotated: Choice = limit
  action direct = slot' = amount(1)
}
