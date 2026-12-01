---- MODULE FairCounters ----
EXTENDS Naturals
CONSTANTS Width, StrongCount
VARIABLE x
Init == x = [i \in 1..Width |-> 0]
Inc(i) == x' = [x EXCEPT ![i] = (@ + 1) % 4]
Next == \E i \in 1..Width : Inc(i)
Spec == Init /\ [][Next]_x
    /\ (\A i \in 1..StrongCount : SF_x(Inc(i)))
    /\ (\A i \in (StrongCount + 1)..Width : WF_x(Inc(i)))
FirstReturns == []<>(x[1] = 0)
====
