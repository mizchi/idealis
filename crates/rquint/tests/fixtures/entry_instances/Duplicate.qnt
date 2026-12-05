module Duplicate {
  import Base(bound = 3, bound = 4).* from "./Base"
  action init = setup
  action step = update
}
