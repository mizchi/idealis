---- MODULE ErrorMixed ----
EXTENDS Integers, Sequences, FiniteSets, TLC
VARIABLE x
Init == x = 0
Next == x' = 1 - x
Safe == x # "a"
====
