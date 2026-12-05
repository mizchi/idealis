module Multiple {
  import Base(bound = 3).* from "./Base"
  import Base(bound = 4).* from "./Base"
  action init = setup
  action step = update
}
