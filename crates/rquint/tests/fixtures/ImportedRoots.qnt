module Counter {
  var x: int
  action init = x' = 1
  action step = x' = x
  val safe = x == 1
}
module ImportedRoots {
  import Counter as C
}
