module Cell {
  var x: int
  action initialize = x' = 0
  action change = x' = 1
  val current = x
}
module Left {
  import Cell as View
  action start = View::initialize
  val leftValue = View::current
}
module Right {
  import Cell as View
  action advance = View::change
  val rightValue = View::current
}
module Main {
  import Left.*
  import Right.*
  action init = start
  action step = advance
  val shared = leftValue == rightValue
  val broken = leftValue == 0
}
