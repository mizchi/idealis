module Leaf {
  pure val A::one = 1
}
module Prefix {
  import Leaf as A
  var x: int
  action init = x' = A::A::one
  action step = x' = x
  val safe = x == 1
}
