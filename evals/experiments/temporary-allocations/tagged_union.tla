---- MODULE tagged_union ----
EXTENDS Integers, Sequences, FiniteSets, TLC, Apalache, Variants

VARIABLES ev, k

Init == ev = Variant("First", 0) /\ k = 0

Next == \/ k < 3000 /\ ev' = (IF k % 2 = 0 THEN Variant("Second", k) ELSE Variant("First", k)) /\ k' = k + 1

Inv == \A i \in 0..100000 : VariantTag(ev) # "Other" /\ i >= 0
====
