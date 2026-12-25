---- MODULE ErrorModulo ----
EXTENDS Integers, Sequences, FiniteSets, TLC
VARIABLE x
Init == x = 0
Next == x' = 5 % (0 - x)
Safe == x < 5
====
