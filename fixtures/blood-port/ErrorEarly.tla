---- MODULE ErrorEarly ----
EXTENDS Integers, Sequences, FiniteSets, TLC
VARIABLE x
Init == x = 0
Next == x' > 0 /\ x' = 1
Safe == x < 5
====
