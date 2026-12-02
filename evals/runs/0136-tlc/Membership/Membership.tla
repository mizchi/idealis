---- MODULE Membership ----
EXTENDS Integers
VARIABLE x
Op(n) == LET S == {n, n + 1} IN n \in S /\ (n + 1) \in S
Init == x = 0
Next == x' = x
Inv == Op(x)
====
