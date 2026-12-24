---- MODULE Election ----
EXTENDS Naturals
CONSTANT N
VARIABLES tokens, asleep, leader
Ring == 1..N
Right(i) == IF i = N THEN 1 ELSE i + 1
Init == tokens = {} /\ asleep = Ring /\ leader = 0
Wake(i) == /\ i \in asleep /\ asleep' = asleep \ {i}
           /\ tokens' = tokens \cup {<<Right(i), i>>} /\ UNCHANGED leader
Pass(t) == /\ t[2] > t[1] \/ t[1] \in asleep
           /\ tokens' = (tokens \ {t}) \cup {<<Right(t[1]), t[2]>>}
           /\ UNCHANGED <<asleep, leader>>
Stop(t) == /\ t[2] < t[1] /\ t[1] \notin asleep /\ tokens' = tokens \ {t}
           /\ UNCHANGED <<asleep, leader>>
Win(t) == /\ t[2] = t[1] /\ leader' = t[2] /\ tokens' = tokens \ {t} /\ UNCHANGED asleep
Next == \/ \E i \in Ring : Wake(i)
        \/ \E t \in tokens : Pass(t) \/ Stop(t) \/ Win(t)
Inv == \A t \in tokens : t[1] \in Ring /\ t[2] \in Ring
====
