module ListSelect {
  var xs: List[int]
  action init = xs' = [1, 2, 3]
  action step = xs' = xs.select(x => x != 2)
  val safe = xs.length() >= 2
  val broken = xs.length() == 3
}
