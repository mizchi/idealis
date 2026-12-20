-- A var child of a var parent: an atom that leaves the child leaves the
-- parent too (issue #207).
var sig P {}
var sig V extends P {}
TwoAtomsInTurn: run { some p: P | p in V and after (p not in V and some V) } for 3 but 3 steps
LeaveVStayP: run { some p: V | after (p in P and p not in V) } for 3 but 3 steps
AllThreeInTurn: run { some disj p, q, r: P | p in V and after (q in V and after r in V) and always lone V } for 3 but 3 steps
