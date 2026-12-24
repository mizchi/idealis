-- A var child of a static parent never changes: an atom once in the child
-- is never in the parent's remainder (BoundsComputer, issue #207).
sig P {}
var sig V extends P {}
TwoAtomsInTurn: run { some p: P | p in V and after (p not in V and some V) } for 3 but 3 steps
JoinLater: run { some p: P | p not in V and after p in V } for 3 but 3 steps
AllThreeInTurn: run { some disj p, q, r: P | p in V and after (q in V and after r in V) and always lone V } for 3 but 3 steps
