---- MODULE Chain ----
EXTENDS Integers
VARIABLE x
Base(n) == [a |-> n, b |-> n + 1]
Step(n) == LET r0 == Base(n) IN LET r1 == [a |-> r0.a + r0.b, b |-> r0.b + r0.a] IN LET r2 == [a |-> r1.a + r1.b, b |-> r1.b + r1.a] IN LET r3 == [a |-> r2.a + r2.b, b |-> r2.b + r2.a] IN LET r4 == [a |-> r3.a + r3.b, b |-> r3.b + r3.a] IN LET r5 == [a |-> r4.a + r4.b, b |-> r4.b + r4.a] IN LET r6 == [a |-> r5.a + r5.b, b |-> r5.b + r5.a] IN LET r7 == [a |-> r6.a + r6.b, b |-> r6.b + r6.a] IN LET r8 == [a |-> r7.a + r7.b, b |-> r7.b + r7.a] IN r8.a
Init == x = Step(1)
Next == x' = x
Inv == TRUE
====
