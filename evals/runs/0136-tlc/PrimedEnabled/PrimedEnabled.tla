---- MODULE PrimedEnabled ----
EXTENDS Integers
VARIABLE x
A(n) == LET r == x + n IN r = x + n /\ x' = (x + 1) % 3 /\ (ENABLED (r = x + n /\ x' = x))'
Init == x = 0
Next == A(1)
Inv == TRUE
====
