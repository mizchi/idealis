module X { pure val saved = 0 }
module Stored { var missing: int
  val saved = missing
}
module Changes { import Stored as X
  pure val zero = 0
}
module ForeignMask {
  import Changes as C
  import X as Y
  var local: int
  val dead = Y::saved
  action init = local' = C::zero
  action step = local' = local
  val safe = local == 0
}
module SameName { import X as X }
