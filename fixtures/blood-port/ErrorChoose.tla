---- MODULE ErrorChoose ----
EXTENDS Integers, Sequences, FiniteSets, TLC
VARIABLE x
Init == x = 0
Next == x' = CHOOSE v \in 1 .. 3 : v > x + 1
Safe == x < 5
====
