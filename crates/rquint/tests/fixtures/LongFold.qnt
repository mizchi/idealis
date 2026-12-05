module LongFold {
  var x: int
  action init = x' = 0
  action step = x' = 1
  val total = range(0, 160).foldl(x, (acc, n) => acc + n)
  val sum = 1.to(4).fold(x, (acc, n) => acc + n)
  val good = total == 12720 + x and sum == 10 + x
  val bad = total == 12720 and sum == 10
}
