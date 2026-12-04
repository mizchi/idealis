module VariantArmOrder {
  type Item = Alpha(int) | Beta(int) | Gamma(int)
  var phase: int

  pure def itemAt(n: int): Item =
    if (n == 0) Alpha(n) else if (n == 1) Beta(n) else Gamma(n)

  pure def direct(subject: Item): int = matchVariant(
    subject, "Alpha", n => 100 + n, "Beta", n => 200 + n, "Alpha", n => 2147483648 + n,
    "_", unused => 900,
  )

  pure def fromMatch(subject: Item): int = match subject {
    | Alpha(n) => 100 + n
    | Beta(n) => 200 + n
    | Alpha(n) => 400 + n
    | _ => 900
  }

  action init = phase' = 0
  action step = phase' = if (phase < 2) phase + 1 else phase

  val expected = if (phase == 0) 100 else if (phase == 1) 201 else 900
  val selectionSafe = and {
    direct(itemAt(phase)) == expected,
    fromMatch(itemAt(phase)) == expected,
  }
  val broken = selectionSafe and direct(itemAt(phase)) != 900
}
