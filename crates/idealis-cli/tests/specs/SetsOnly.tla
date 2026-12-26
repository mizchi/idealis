---- MODULE SetsOnly ----
EXTENDS FiniteSets
VARIABLE x
Init == x = 0
Next == x' = 1 - x
Safe == Cardinality({x}) = 1
====
