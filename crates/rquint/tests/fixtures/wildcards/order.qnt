module Base {
  pure val amount = 1
}

module Alias {
  pure val amount = 9
}

module Next {
  pure val amount = 8
}

module Main {
  import Base as Alias
  import Alias as Next
  import Next.*
  import Next as Later
  var count: int
  action init = count' = amount
  action step = count' = amount
  val safe = count == 1 and count == Later::amount
}
