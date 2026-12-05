module Wheel {
  pure val expected = 0
}

module OtherWheel {
  pure val expected = 2
}

module ReviewExportAlias {
  import Wheel.*
  import Wheel as W
  export Wheel.*

  var phase: int
  action init = phase' = expected
  action step = phase' = W::expected + 1 - phase
  val good = phase.in(Set(expected, W::expected + 1))
  val broken = phase == W::expected
}
