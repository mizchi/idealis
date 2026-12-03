module Source {
  pure val one = 1
}
module Real {
  pure val one = 2
}
module Masked {
  import Source as Real
  import Real as Other
  var x: int
  action init = x' = Other::one
  action step = x' = x
  val safe = x == 1
}
