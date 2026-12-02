---- MODULE Chain ----
EXTENDS Integers
VARIABLE x
Base(n) == [a |-> n, b |-> n + 1]
Step(n) == LET r0 == Base(n) IN LET r1 == [a |-> r0.a + r0.b, b |-> r0.b + r0.a] IN r1.a
Init == x = Step(1)
Next == x' = x
Inv == TRUE
====
