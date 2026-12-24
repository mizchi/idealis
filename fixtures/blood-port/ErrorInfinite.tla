---- MODULE ErrorInfinite ----
EXTENDS Integers, Sequences, FiniteSets, TLC
VARIABLE x
Init == x = 0
Next == x' \in Nat
Safe == x < 5
====
