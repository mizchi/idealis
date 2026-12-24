---- MODULE ErrorBoolean ----
EXTENDS Integers, Sequences, FiniteSets, TLC
VARIABLE x
Init == x = 0
Next == IF x THEN x' = 1 ELSE x' = 2
Safe == x < 5
====
