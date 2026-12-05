module CollectionOps {
  var x: int
  action init = x' = 0
  action step = x' = 1
  val product = tuples(Set(x, 2), Set(3), Set(4)) == Set((x, 3, 4), (2, 3, 4)) and tuples(Set(1), Set()) == Set()
  val oneFactor = tuples(Set(x, 2)) == Set(x, 2)
  val noFactors = tuples().size() == 1
  val nested = tuples(tuples(Set(1), Set(2)), Set(x)) == Set(((1, 2), x))
  val interval = range(-2, 1) == List(-2, -1, 0) and range(x, x) == List()
  val positions = List(7, x).indices() == Set(0, 1) and List().indices() == Set()
  val segment = List(4, 5, 6).slice(x, 2) == (if (x == 0) List(4, 5) else List(5)) and List(4).slice(1, 1) == List()
  val update = List(4, 5).replaceAt(x, 8) == (if (x == 0) List(8, 5) else List(4, 8))
  val mapping = Map().keys() == Set() and Map(0 -> 3, 1 -> 4).get(x) == x + 3 and Map((x + 2) -> 7, 8 -> 9).get(x + 2) == 7
  val repeatedKey = Map(x -> 5, x -> 7).get(x) == 7
  val wrong = List(7, 8).replaceAt(x, 9) == List(9, 8)
  val invalidSlice = List(7).slice(1, 0) == List()
  val invalidUpdate = List(7).replaceAt(1, 3) == List(7)
  val invalidRange = range(2, 0) == List()
  val mapUpdate = Map(0 -> 3).set(0, x).get(0) == x
  val mapInsert = Map(0 -> 3).put(1, x) == Map(0 -> 3, 1 -> x)
  val missingMapKey = Map(0 -> 3).set(1, x) == Map(0 -> 3)
}
