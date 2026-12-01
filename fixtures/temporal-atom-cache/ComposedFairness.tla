---- MODULE ComposedFairness ----
EXTENDS Naturals
VARIABLE x
Init == x = [i \in 1..4 |-> 0]
Inc1 == x' = [x EXCEPT ![1] = (@ + 1) % 4]
Inc2 == x' = [x EXCEPT ![2] = (@ + 1) % 4]
Inc3 == x' = [x EXCEPT ![3] = (@ + 1) % 4]
Inc4 == x' = [x EXCEPT ![4] = (@ + 1) % 4]
System == Inc1 \/ Inc2 \/ Inc3
Next == System \/ Inc4
Fair == WF_x(Inc1 /\ x[2] \in 0..3)
Spec == Init /\ [][Next]_x /\ Fair
FirstReturns == []<>(x[1] = 0)
LastReturns == []<>(x[4] = 0)
====
