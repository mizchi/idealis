module Digits {
  pure def turn(n: int): int = (n + 1) % 3
}

module DigitPairs {
  import Digits.turn
  var x: int
  var y: int

  action init = all { x' = 0, y' = 0 }

  action step = {
    nondet token = Set(0, 1).oneOf()
    nondet digit = Set(0, 1, 2).oneOf()
    val first = turn(digit)
    val second = turn(first)
    all { x' = first, y' = second }
  }

  action guarded = {
    nondet token = Set(0, 1).oneOf()
    nondet digit = Set(0, 1, 2).oneOf()
    val first = turn(digit)
    val second = turn(first)
    all { digit >= 0, x' = first, y' = second }
  }

  action independent = {
    nondet token = Set(0, 1).oneOf()
    nondet digit = Set(0, 1, 2).oneOf()
    val first = turn(digit)
    val second = turn(turn(digit))
    all { x' = first, y' = second }
  }

  action single = {
    nondet token = Set(0, 1).oneOf()
    nondet digit = Set(0, 1, 2).oneOf()
    val first = turn(digit)
    all { x' = first, y' = turn(first) }
  }

  val safe = x < 3 and y < 3
  val broken = x < 2
}
