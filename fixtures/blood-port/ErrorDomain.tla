---- MODULE ErrorDomain ----
EXTENDS Integers, Sequences, FiniteSets, TLC
VARIABLE x
Init == x = 0
Next == x' = <<1, 2>>[x + 1]
Safe == x < 5
====
