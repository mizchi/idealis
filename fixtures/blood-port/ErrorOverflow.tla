---- MODULE ErrorOverflow ----
EXTENDS Integers, Sequences, FiniteSets, TLC
VARIABLE x
Init == x = 0
Next == x' = IF x = 0 THEN 2147483647 ELSE x + 1
Safe == x >= 0
====
