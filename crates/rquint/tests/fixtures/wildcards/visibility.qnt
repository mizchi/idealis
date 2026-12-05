module Cell {
  var x: int
  var spare: int
  action setX = x' = 0
  action setAll = all { x' = 0, spare' = 7 }
  val current = x
}

module Main {
  import Cell.*
  action init = setX
  action step = setAll
  val safe = current == 0
}
