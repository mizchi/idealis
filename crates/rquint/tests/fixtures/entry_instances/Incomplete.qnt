module Pair {
  const first: int
  const second: int
  pure val total = first + second
}
module Incomplete {
  import Pair(first = 3).*
  action init = true
  action step = true
}
