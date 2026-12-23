---- MODULE Registers ----
EXTENDS Naturals
CONSTANT N
VARIABLES a, b, c, d, e, f
Init == a = 0 /\ b = 0 /\ c = 0 /\ d = 0 /\ e = 0 /\ f = 0
Next == \/ a < N /\ a' = a + 1 /\ UNCHANGED <<b, c, d, e, f>>
        \/ b < a /\ b' = b + 1 /\ UNCHANGED <<a, c, d, e, f>>
        \/ c < b /\ c' = c + 1 /\ UNCHANGED <<a, b, d, e, f>>
        \/ d < N /\ d' = d + 1 /\ UNCHANGED <<a, b, c, e, f>>
        \/ e < d /\ e' = e + 1 /\ UNCHANGED <<a, b, c, d, f>>
        \/ f < e /\ f' = f + 1 /\ UNCHANGED <<a, b, c, d, e>>
Inv == c <= a /\ f <= d
====
