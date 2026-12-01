---- MODULE TwoUses ----
EXTENDS Integers
VARIABLE x
Op(n) == \A i \in 1..2 : LET r == [a |-> i + n] IN r.a = i + n /\ r = [a |-> i + n]
Init == x = 0
Next == x' = x
Inv == Op(x)
====
