---- MODULE Unref ----
EXTENDS Integers
Bad == CHOOSE y \in {} : TRUE
T == [k \in 0..3 |-> k + 1]
VARIABLE x
Init == x = 0
Next == x' = IF x > 5 THEN Bad ELSE T[x] - x
Inv == x \in 0..1
====
