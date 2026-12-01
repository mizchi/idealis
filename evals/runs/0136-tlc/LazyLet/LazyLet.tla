---- MODULE LazyLet ----
EXTENDS Integers
VARIABLE x
Op(n) == LET f == [i \in 0..n |-> IF i = 1 THEN CHOOSE y \in {} : TRUE ELSE i] IN f[0] + f[n]
Init == x = 0
Next == x' = x
Inv == Op(2) = 2
====
