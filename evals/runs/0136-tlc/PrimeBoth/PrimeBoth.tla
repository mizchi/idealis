---- MODULE PrimeBoth ----
EXTENDS Integers
VARIABLE x
Op(n) == LET r == x + n IN r = x + n /\ x' = x + 1 /\ r' = x + 1 + n
Init == x = 0
Next == x < 3 /\ Op(1)
Inv == TRUE
====
