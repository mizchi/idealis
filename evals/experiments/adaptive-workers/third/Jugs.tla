---- MODULE Jugs ----
EXTENDS Naturals
VARIABLES a, b, c
Min(x, y) == IF x < y THEN x ELSE y
Init == a = 0 /\ b = 0 /\ c = 0
Next == \/ a' = 41 /\ UNCHANGED <<b, c>>
        \/ b' = 37 /\ UNCHANGED <<a, c>>
        \/ c' = 0 /\ UNCHANGED <<a, b>>
        \/ a' = 0 /\ UNCHANGED <<b, c>>
        \/ b' = 0 /\ UNCHANGED <<a, c>>
        \/ LET m == Min(a, 37 - b) IN a' = a - m /\ b' = b + m /\ UNCHANGED c
        \/ LET m == Min(b, 41 - a) IN b' = b - m /\ a' = a + m /\ UNCHANGED c
        \/ LET m == Min(b, 53 - c) IN b' = b - m /\ c' = c + m /\ UNCHANGED a
        \/ LET m == Min(c, 41 - a) IN c' = c - m /\ a' = a + m /\ UNCHANGED b
Inv == a <= 41 /\ b <= 37 /\ c <= 53
====
