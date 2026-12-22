module Pair {
  pure def plusPair(a: int, b: int): int = a + b
  pure def applyPair(f: (int, int) => int, a: int, b: int): int = f(a, b)
  var x: int
  action init = x' = 0
  action step = x' = applyPair(plusPair, x, 1) % 3
  val safe = x < 3
  val broken = x < 2
}
