module Wheel {
  var phase: int
  action begin = phase' = 0
  action advance = phase' = 1
}
module MainExport {
  import Wheel.*
  export Wheel.*
  action init = begin
  action step = advance
  val good = phase >= 0
  val broken = phase == 0
}
