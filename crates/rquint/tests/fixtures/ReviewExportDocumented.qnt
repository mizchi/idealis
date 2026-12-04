module Wheel {
  var phase: int
  action begin = phase' = 0
  action advance = phase' = 1 - phase
}

module ReviewExportDocumented {
  import Wheel.*
  /// Public wheel actions
  export Wheel.*

  action init = begin
  action step = advance
  val good = phase.in(Set(0, 1))
  val broken = phase == 0
}
