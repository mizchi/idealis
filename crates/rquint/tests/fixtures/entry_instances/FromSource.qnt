module FromSource {
  import Base(bound = 3).* from "./Base"
  action init = setup
  action step = update
  val safe = slot == 3
}
