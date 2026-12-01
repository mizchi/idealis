---- MODULE NextRead ----
EXTENDS Integers
VARIABLE x
Op(n) == LET r == x' + n IN \/ (x' = 1 /\ r = 1 + n) \/ (x' = 2 /\ r = 2 + n)
Init == x = 0
Next == x = 0 /\ Op(0)
Inv == TRUE
====
