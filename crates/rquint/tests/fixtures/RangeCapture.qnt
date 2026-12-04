module S { var from_1: int }
module RangeCapture {
  import S as q
  action init = q::from_1' = 2
  action step = q::from_1' = q::from_1
  val aSafe = range(0, q::from_1).length() == 0
}
