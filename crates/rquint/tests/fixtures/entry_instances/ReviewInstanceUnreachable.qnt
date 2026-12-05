module Side {
  import Base as Plain from "./Base"
}

module ReviewInstanceUnreachable {
  import Base(bound = 3).* from "./Base"
  action init = setup
  action step = update
  val safe = slot == 3
  val broken = slot == 4
}
