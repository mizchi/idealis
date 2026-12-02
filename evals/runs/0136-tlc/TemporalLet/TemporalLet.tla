---- MODULE TemporalLet ----
EXTENDS Integers
VARIABLE x
Init == x = 0
Next == x' = (x + 1) % 4
Spec == Init /\ [][Next]_x /\ WF_x(Next)
P(c) == []<>(LET r == x + c IN r = c + 3)
Prop == P(1)
====
