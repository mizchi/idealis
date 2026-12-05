module Aliased {
  import Base(bound = 3) as Alias from "./Base"
  action init = Alias::setup
  action step = Alias::update
}
