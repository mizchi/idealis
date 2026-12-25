---- MODULE ErrorSet ----
EXTENDS Integers, Sequences, FiniteSets, TLC
VARIABLE x
Init == x = 0
Next == x' = Cardinality(x)
Safe == x < 5
====
