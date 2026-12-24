---- MODULE ErrorAssert ----
EXTENDS Integers, Sequences, FiniteSets, TLC
VARIABLE x
Init == x = 0
Next == x' = x + 1 /\ Assert(x < 2, "too far")
Safe == TRUE \/ x = 0
====
