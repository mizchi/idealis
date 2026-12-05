module Side {
  import Base as Plain from "./Base"
}

module Bridge {
  import Side as Indirect
}

module ReviewInstanceReachable {
  import Base(bound = 3).* from "./Base"
  import Bridge as Via
  action init = setup
  action step = update
  val safe = slot == 3
}
