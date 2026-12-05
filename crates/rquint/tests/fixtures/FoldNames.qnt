module FoldNames {
  var x: int
  action init = x' = 0
  action step = x' = x
  val safe = Set("rquintMarker", "q_nativeFold_1").fold("", (acc, s) => s) == "q_nativeFold_1"
}
