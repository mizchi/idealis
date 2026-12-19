module Math {
  pure val hiddenOnly = true
  pure def unused(n: int): int = n + 100
  pure def limit(n: int): int = n % 3
  pure def advance(n: int): int = limit(n + 1)
}
module OneName {
  import Math.advance
  pure def unused(n: int): int = n
  var x: int
  action init = x' = 0
  action step = x' = advance(x)
  val safe = unused(x) < 3
  val broken = x < 2
}
