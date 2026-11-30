---- MODULE LazyErr ----
EXTENDS Integers
T == [k \in 0..3 |-> IF k = 2 THEN CHOOSE y \in {} : TRUE ELSE k + 1]
VARIABLE x
Init == x = 0
Next == x' = T[x] - x
Inv == x \in 0..1
====
