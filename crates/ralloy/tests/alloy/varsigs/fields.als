-- Fields of a var signature and fields ranging over one (issue #207):
-- each declaration holds in every state with the members of that state.
sig T {}
var sig V { f: lone T, var g: set T }
sig S { h: lone V, var k: set V }
StaticFieldOwnerLeaves: run { some f and after no V } for 2 but 3 steps
StaticFieldKeepsOwner: check { always (f.T in V) } for 2 but 3 steps
StaticFieldAcrossStates: check { (some v: V | some v.f) implies after (some V) } for 2 but 3 steps
VarFieldOwner: check { always (g.T in V) } for 2 but 3 steps
StaticColumnLeaves: run { some h and after no V } for 2 but 3 steps
StaticColumnKept: check { always (S.h in V) } for 2 but 3 steps
VarColumn: check { always (S.k in V) } for 2 but 3 steps
VarColumnLeaves: run { some k and after (no V and some S) } for 2 but 3 steps
LoneOnStatic: check { always (all v: V | lone v.f) } for 2 but 3 steps
