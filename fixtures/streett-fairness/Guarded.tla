---- MODULE Guarded ----
EXTENDS Naturals
VARIABLE x
Init == x = 0
Enter == x = 0 /\ x' = 1
Back == x = 1 /\ x' = 0
EscapeFrom(p) == x = p /\ x' = 2
Escape == EscapeFrom(1)
Next == Enter \/ Back \/ Escape
Strong == Init /\ [][Next]_x /\ WF_x(Enter) /\ SF_x(Escape)
Weak == Init /\ [][Next]_x /\ WF_x(Enter) /\ WF_x(Escape)
Refine == Init /\ [][Next]_x /\ SF_x(Escape)
Witness == Init /\ [][Next]_x /\ SF_x(Enter) /\ SF_x(Back)
Quantified == Init /\ [][Next]_x /\ WF_x(Enter)
    /\ (\A p \in 0..1 : p \in {1} => SF_x(EscapeFrom(p)))
Alternative == Init /\ [][Next]_x
    /\ (\A p \in {1} : SF_x(EscapeFrom(p)) \/ SF_x(Back))
Bad == x \div x = 1 /\ x' = 2
Invalid == Init /\ [][Next]_x /\ SF_x(Bad)
InvalidConditional == Init /\ [][Next]_x /\ SF_x(Escape)
    /\ (\A p \in {0} : p = 1 => SF_x(Bad))
Down == x = 2 /\ x' = 1
Exit == x = 2 /\ x' = 3
ChainNext == Next \/ Down \/ Exit
Cascade == Init /\ [][ChainNext]_x /\ WF_x(Enter) /\ SF_x(Escape) /\ SF_x(Exit)
ReachesTwo == <>(x = 2)
ReachesThree == <>(x = 3)
StartsAtZero == <>(x = 0)
====
