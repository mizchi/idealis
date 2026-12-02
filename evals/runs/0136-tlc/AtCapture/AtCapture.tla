---- MODULE AtCapture ----
EXTENDS Integers
VARIABLE x
Op(n, f) == \A k \in 1..2 : [f EXCEPT ![k] = LET r == @ + n IN r + r][k] = 2 * (f[k] + n)
Init == x = 0
Next == x' = x
Inv == Op(x, [j \in 1..2 |-> j * 10])
====
