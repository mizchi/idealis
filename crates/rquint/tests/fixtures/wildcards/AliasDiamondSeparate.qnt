module Cell {
  var x: int
  action initialize = x' = 0
  action change = x' = 1
  val current = x
}
module Left {
  import Cell as View
  action start = View::initialize
  action advance = View::change
  val leftValue = View::current
}
module Right {
  import Cell as View
  action advanceOther = View::change
  val rightValue = View::current
}
module Main {
  import Left.*
  import Right as Other
  action init = start
  action step = Other::advanceOther
  val separate = leftValue == Other::rightValue
}
