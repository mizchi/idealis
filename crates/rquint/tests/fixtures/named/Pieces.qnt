module Shapes {
  type Shape = Dot | Line(int)
  pure def weight(s: Shape): int = match s { | Dot => 0 | Line(n) => n }
}

module Pieces {
  import Shapes.Shape
  import Shapes.Dot
  import Shapes.Line
  import Shapes.weight
  var s: Shape
  action init = s' = Dot
  action step = s' = if (weight(s) < 3) Line(weight(s) + 1) else Dot
  val safe = weight(s) <= 3
  val broken = weight(s) < 2
}
