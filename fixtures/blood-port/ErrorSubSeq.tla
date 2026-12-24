---- MODULE ErrorSubSeq ----
EXTENDS Integers, Sequences, FiniteSets, TLC
VARIABLE x
Init == x = 0
Next == x' = Len(SubSeq(<<1, 2>>, x, 2))
Safe == x < 5
====
