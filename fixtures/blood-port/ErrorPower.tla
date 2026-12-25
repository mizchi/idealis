---- MODULE ErrorPower ----
EXTENDS Integers, Sequences, FiniteSets, TLC
VARIABLE x
Init == x = 0
Next == x' = 0 ^ x
Safe == x < 5
====
