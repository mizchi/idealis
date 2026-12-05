module Coexists {
  import Base(bound = 3).* from "./Base"
  import Base as Plain from "./Base"
  action init = setup
  action step = update
}
