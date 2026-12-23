---- MODULE Paxos ----
EXTENDS Naturals, FiniteSets
CONSTANTS Acceptors, Ballots, Values
VARIABLES promised, accepted, msgs
Init == /\ promised = [a \in Acceptors |-> 0] /\ accepted = [a \in Acceptors |-> [bal |-> 0, val |-> 0]]
        /\ msgs = {}
Quorum(S) == 2 * Cardinality(S) > Cardinality(Acceptors)
Promise(a, b) == /\ promised[a] < b /\ promised' = [promised EXCEPT ![a] = b]
                 /\ msgs' = msgs \cup {[from |-> a, bal |-> b, last |-> accepted[a].bal, val |-> accepted[a].val]}
                 /\ UNCHANGED accepted
Safe(b, v) == \E Q \in SUBSET {m \in msgs : m.bal = b} :
    /\ Quorum({m.from : m \in Q})
    /\ \A m \in Q : m.val = 0 \/ m.val = v \/ \E k \in Q : k.last > m.last
Accept(a, b, v) == /\ promised[a] <= b /\ accepted[a].bal < b /\ Safe(b, v)
                   /\ \A o \in Acceptors : accepted[o].bal = b => accepted[o].val = v
                   /\ accepted' = [accepted EXCEPT ![a] = [bal |-> b, val |-> v]]
                   /\ promised' = [promised EXCEPT ![a] = b] /\ UNCHANGED msgs
Next == \E a \in Acceptors, b \in Ballots : Promise(a, b) \/ \E v \in Values : Accept(a, b, v)
Inv == \A a, o \in Acceptors : accepted[a].bal = accepted[o].bal => accepted[a].val = accepted[o].val
====
