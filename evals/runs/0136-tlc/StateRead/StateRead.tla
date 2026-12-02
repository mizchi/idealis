---- MODULE StateRead ----
EXTENDS Integers
VARIABLE x
Op(n) == LET r == x + n IN LET s == r + r IN s + s
Init == x = 0
Next == x' = (x + 1) % 3
Inv == Op(1) = 4 * (x + 1)
====
