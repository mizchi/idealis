module Cell {
  var x: int
  action setTo(v: int): bool = x' = v
  val current = x
}

module First {
  import Cell.*
  action start = setTo(0)
  val first = current
}

module Second {
  import Cell.*
  action advance = setTo(if (current < 1) current + 1 else current)
  val second = current
}

module Main {
  import First.*
  import Second.*
  import Cell.*
  import Cell.*
  action init = start
  action step = advance
  val safe = first == second and current <= 1
  val broken = current == 0
}
