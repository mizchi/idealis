module UnusedState {
  import Base(bound = 3).* from "./Base"
  var own: int
  action init = own' = 0
  action step = own' = own
  val safe = bound == 3
}
