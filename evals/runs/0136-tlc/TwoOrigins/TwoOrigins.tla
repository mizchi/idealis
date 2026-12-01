---- MODULE TwoOrigins ----
EXTENDS Integers
VARIABLE x
Op(a, b) == LET G(p) == LET q == p + 1 IN q + q IN G(a) + G(b)
Init == x = 0
Next == x' = x
Inv == Op(x + 1, x + 2) = 4 * x + 10
====
