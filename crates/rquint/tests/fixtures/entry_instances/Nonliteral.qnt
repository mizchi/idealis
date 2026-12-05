module Nonliteral {
  import Base(bound = 1 + 2).* from "./Base"
  action init = setup
  action step = update
}
