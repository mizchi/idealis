---- MODULE BoundCapture ----
EXTENDS Integers
VARIABLE x
Op(n) == \A i \in 1..3 : LET v == i + n IN v = i + n
Init == x = 0
Next == x' = x
Inv == Op(x)
====
