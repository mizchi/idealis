---- MODULE Big257 ----
EXTENDS Integers, FiniteSets
VARIABLE x
Op(n) == LET s == {i + n : i \in 1..256} IN Cardinality(s) + Cardinality(s)
Init == x = 0
Next == x' = x
Inv == Op(x) = 512
====
