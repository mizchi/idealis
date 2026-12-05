module Base {
  const bound: int
  var slot: int
  action setup = slot' = bound
  action update = slot' = slot
}
