---- MODULE repro_variant_tag ----
EXTENDS Integers, FiniteSets, Variants

N == 30000
K == 100

VARIABLES x, n

A == Variant("A", [tag |-> "UNIT"])
B == Variant("B", [tag |-> "UNIT"])
C == Variant("C", [tag |-> "UNIT"])
D == Variant("D", [tag |-> "UNIT"])

Score(v, i) == IF VariantTag(v) = "A" THEN i ELSE IF VariantTag(v) = "B" THEN i + 1 ELSE IF VariantTag(v) = "C" THEN i + 2 ELSE i + 3

Total(v) == Cardinality({ i \in 1..K : Score(v, i) % 2 = 0 })

Init == x = A /\ n = 0

Next == n < N /\ n' = n + 1 /\ x' \in {A, B, C, D}

Inv == Total(x) >= 0
====
