---- MODULE EnabledLet ----
EXTENDS Integers
VARIABLE x
Op(n) == ENABLED (LET r == x + n IN LET s == r + r IN x' = s + s)
Init == x = 0
Next == x < 3 /\ Op(1) /\ x' = x + 1
Inv == TRUE
====
