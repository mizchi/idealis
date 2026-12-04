module QualifiedState {
  var variant_1: int
  var variantKey_2: int
  var variantKey_3: int
}

module VariantCapture {
  import QualifiedState as q

  type Item = count(int) | flag(bool)
  val aSafe = and {
    matchVariant(count(q::variant_1), "_", payload => payload == q::variant_1),
    match flag(true) { | _ => q::variant_1 <= q::variantKey_2 + q::variantKey_3 },
  }

  action init = all { q::variant_1' = 0, q::variantKey_2' = 1, q::variantKey_3' = 1 }
  action step = all {
    q::variant_1' = if (q::variant_1 < 2) q::variant_1 + 1 else q::variant_1,
    q::variantKey_2' = q::variantKey_2,
    q::variantKey_3' = q::variantKey_3,
  }
}
