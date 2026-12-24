-- An abstract var signature, var children, and static signatures inside
-- a var one (issue #207). Atoms never move between var children.
abstract var sig A {}
var sig B, C extends A {}
var sig P {}
sig Q extends P {}
sig R in P {}
AbstractCovered: check { always (A = B + C) } for 3 but 3 steps
ChildrenDisjoint: check { always no (B & C) } for 3 but 3 steps
CanMove: run { some b: B | after (b in C) } for 3 but 3 steps
StaticInVar: check { always (Q in P) } for 3 but 3 steps
StaticInVarIn: check { always (R in P) } for 3 but 3 steps
PCanShrink: run { some P and after no P } for 3 but 3 steps
PCanShrinkWithQ: run { some Q and after no P } for 3 but 3 steps
