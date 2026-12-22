module InlinePair {
  pure def evaluate(f: (int, int) => int, a: int, b: int): int = f(a, b)
  pure def advance(n: int, delta: int): int =
    evaluate((left, right) => left + right + delta, n, 0)
  var x: int
  action init = x' = 0
  action step = x' = advance(x, 1) % 3
  val safe = x < 3
  val broken = x < 2
}
