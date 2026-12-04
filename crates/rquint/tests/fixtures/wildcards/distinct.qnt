module Cell {
  var x: int
  action start = x' = 0
  action advance = x' = x
  val current = x
}

module Wrapper {
  import Cell.*
  action init = start
  action step = advance
  val live = current
}

module Main {
  import Wrapper.*
  import Wrapper as Other
  val safe = live == Other::live
}
