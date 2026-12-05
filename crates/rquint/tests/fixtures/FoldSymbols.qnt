module FoldSymbols {
  var x: int
  action init = x' = 0
  action step = x' = 1
  val Guess = 1.to(2).fold(x, (a, e) => a + e)
  val good = Guess == x + 3
  val bad = Guess == 3
}
