module SeedAction {
  pure def plusPair(a: int, b: int): int = a + b
  var x: int
  action writePair(combine: (int, int) => int, a: int, b: int): bool =
    x' = combine(a, b) % 5
  action init = writePair((left, right) => left - right, 5, 2)
  action fromName = writePair(plusPair, 5, 2)
  action fromZero = x' = 0
  action step = writePair(plusPair, x, 1)
  action inlineStep = writePair((left, right) => left + right, x, 1)
  val safe = x >= 0 and x < 5
  val beforeFour = x != 4
  val beforeThree = x != 3
  val beforeOne = x != 1
}
