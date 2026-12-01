---- MODULE FairCounters ----
EXTENDS Naturals
VARIABLE x
Init == x = [i \in 1..9 |-> 0]
Inc1 == x' = [x EXCEPT ![1] = (@ + 1) % 4]
Inc2 == x' = [x EXCEPT ![2] = (@ + 1) % 4]
Inc3 == x' = [x EXCEPT ![3] = (@ + 1) % 4]
Inc4 == x' = [x EXCEPT ![4] = (@ + 1) % 4]
Inc5 == x' = [x EXCEPT ![5] = (@ + 1) % 4]
Inc6 == x' = [x EXCEPT ![6] = (@ + 1) % 4]
Inc7 == x' = [x EXCEPT ![7] = (@ + 1) % 4]
Inc8 == x' = [x EXCEPT ![8] = (@ + 1) % 4]
Inc9 == x' = [x EXCEPT ![9] = (@ + 1) % 4]
Next == \/ Inc1
        \/ Inc2
        \/ Inc3
        \/ Inc4
        \/ Inc5
        \/ Inc6
        \/ Inc7
        \/ Inc8
        \/ Inc9
Fair == WF_x(Inc1) /\ WF_x(Inc2) /\ WF_x(Inc3) /\ WF_x(Inc4) /\ WF_x(Inc5) /\ WF_x(Inc6) /\ WF_x(Inc7) /\ WF_x(Inc8) /\ WF_x(Inc9)
Spec == Init /\ [][Next]_x /\ Fair
\* The last counter has no fairness, so it may stop forever.
SpecMissing == Init /\ [][Next]_x /\ WF_x(Inc1) /\ WF_x(Inc2) /\ WF_x(Inc3) /\ WF_x(Inc4) /\ WF_x(Inc5) /\ WF_x(Inc6) /\ WF_x(Inc7) /\ WF_x(Inc8)
FirstReturns == []<>(x[1] = 0)
LastReturns == []<>(x[9] = 0)
====
