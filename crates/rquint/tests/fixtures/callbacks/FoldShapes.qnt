module FoldShapes {
  type Shape = Dot | Line(int)
  pure val items = Set(Dot, Line(2))
  pure def weight(s: Shape): int = match s { | Dot => 0 | Line(n) => n }
  pure val plain = items.fold(Set(), (acc, s) => acc.union(Set(weight(s))))
  pure val nested = items.fold(Set(), (acc, s) => {
    val w = weight(s)
    acc.union(Set(w, w + 1))
  })
  pure val identity = items.fold(Set(), (acc, s) => acc.union(Set(s)))
  pure val numbered = Set({n: 0}, {n: 2}).fold(Set(), (acc, r) => acc.union(Set(r.n)))
  pure val dependent = items.fold(0, (acc, s) => acc * 2 + weight(s))
  var x: int
  action init = x' = 0
  action step = x' = 1 - x
  val plainOK = plain == Set(0, 2)
  val nestedOK = nested == Set(0, 1, 2, 3)
  val identityOK = identity == items
  val numberedOK = numbered == Set(0, 2)
  val orderSensitive = dependent == 2
}
