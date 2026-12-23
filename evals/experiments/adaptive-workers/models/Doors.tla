---- MODULE Doors ----
EXTENDS Naturals
CONSTANT N
VARIABLES floor, open, up
Init == floor = 0 /\ open = FALSE /\ up = TRUE
Toggle == open' = ~open /\ UNCHANGED <<floor, up>>
Travel == ~open /\ floor' = (IF up THEN floor + 1 ELSE floor - 1) /\ (IF up THEN floor < N ELSE floor > 0) /\ UNCHANGED <<open, up>>
Turn == up' = ~up /\ UNCHANGED <<floor, open>>
Next == Toggle \/ Travel \/ Turn
Inv == \A i \in 0..1 : floor + i <= N + 1
====
