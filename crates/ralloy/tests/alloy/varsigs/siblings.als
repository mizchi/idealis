-- Var siblings: an atom of one is never one of the other (issue #207).
sig A {}
var sig B, C extends A {}
CanMove: run { some b: B | after (b in C) } for 3 but 3 steps
abstract sig D {}
var sig E, F extends D {}
CanMoveAbstract: run { some e: E | after (e in F) } for 3 but 3 steps
