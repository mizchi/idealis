---- MODULE Actions ----
\* The forms an action can take, and arguments that are evaluated late.
EXTENDS Naturals, Sequences
VARIABLES n, set, seq, phase
vars == <<n, <<set, seq>>, phase>>
Set(v, e) == v' = e
Keep(v) == v' = v
Do(Action(_), m) == Action(m)
Both(A, B) == A /\ B
Pick(S) == \E e \in S : /\ e \notin set /\ set' = set \cup {e}
After(e) == e > 1
Add(m) == /\ n + m <= 4 /\ Set(n, n + m)
Up == /\ phase = "up"
      /\ \E m \in 1 .. 2 : Do(Add, m)
      /\ IF n' = 4 THEN phase' = "down" ELSE phase' \in {"up", "down"}
      /\ UNCHANGED <<set, seq>>
Down == LET less == n - 1 IN
        /\ phase = "down" /\ n > 0
        /\ Both(Set(n, less), Keep(seq))
        /\ CASE less = 0 -> phase' = "up" [] less > 0 /\ less < 3 -> phase' = "down" [] OTHER -> phase' \in {"up"}
        /\ Pick({n, less}) \/ (set = {0, 1, 2, 3, 4} /\ set' = {})
Queue == /\ Len(seq) < 2
         /\ seq' = Append(seq, n)
         /\ n' = n /\ After(n')
         /\ UNCHANGED vars \/ UNCHANGED <<set, phase>>
Fresh == /\ seq # <<>>
         /\ \A i \in 1 .. 1 : seq' = Tail(seq)
         /\ n' = Head(seq) /\ set' = {Head(seq)} \cap set /\ Keep(phase)
Swap == ENABLED Fresh /\ ~ENABLED (Queue /\ n' = n) /\ <<phase' = "up" /\ UNCHANGED <<n, set, seq>>>>_phase
Next == Up \/ Down \/ Swap \/ [Fresh]_vars
Init == /\ phase \in {"up", "down"}
        /\ \E m \in 0 .. 1 : n = m /\ set = {m, m + 1} \ {n}
        /\ \/ seq = <<>>
           \/ LET first == n + 1 IN seq = <<first, 3>>
Range == n \in 0 .. 4 /\ set \subseteq 0 .. 4 /\ Len(seq) <= 2
Short == ~(phase = "up" /\ n = 3 /\ seq = <<>>)
====
