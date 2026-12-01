---- MODULE UnreadError ----
EXTENDS Integers
VARIABLE x
Op(n) == LET bad == CHOOSE y \in {} : TRUE IN LET ok == n + 1 IN ok
Init == x = 0
Next == x' = x
Inv == Op(x) >= 0
====
