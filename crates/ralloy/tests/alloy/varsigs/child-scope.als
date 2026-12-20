-- A var child whose derived scope is below its parent's: its scope bounds
-- the atoms it ever holds (issue #207).
abstract var sig A {}
var sig B extends A {}
sig C extends A {}
BChanges: run { one B and B != B' and after one B } for 3 but 2 C, 3 steps
BChangesWithRoom: run { one B and B != B' and after one B } for 3 but 1 C, 3 steps
BTwoAtOnce: run { #B = 2 } for 3 but 1 C, 3 steps
