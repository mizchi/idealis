-- Static and var subset signatures take their parents' scopes after the
-- parents are raised for an exact grandchild (CodeRabbit on #414).
sig P {}
sig C extends P {}
sig G extends C {}
sig S in C {}
var sig V in P {}
FullChild: run { S = C and #S = 2 } for 1 but exactly 2 G, 2 steps
VarFull: run { eventually V = P and #P = 2 } for 1 but exactly 2 G, 2 steps
VarBound: check { always #V <= 1 } for 1 but exactly 2 G, 2 steps
