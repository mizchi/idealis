---- MODULE Chain ----
EXTENDS Integers
VARIABLE x
Base(n) == [a |-> n, b |-> n + 1]
Step(n) == LET r0 == Base(n) IN LET r1 == [a |-> r0.a + r0.b, b |-> r0.b + r0.a] IN LET r2 == [a |-> r1.a + r0.b, b |-> r1.b + r0.a] IN LET r3 == [a |-> r2.a + r1.b, b |-> r2.b + r1.a] IN LET r4 == [a |-> r3.a + r2.b, b |-> r3.b + r2.a] IN r4.a
Init == x = Step(1)
Next == x' = x
Inv == TRUE
====
