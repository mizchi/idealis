-- A signature fact holds in every state for the members of that state,
-- `always (all this: V | ...)` (TranslateAlloyToKodkod).
sig A {}
var sig W in A {}
var sig V in A {} { this not in W }
var sig X { var g: set A } { some g }
VarOwnerLater: run { no V and after (some V and V in W) } for 2 but 2 steps
VarOwnerFirst: run { some V and V in W } for 2 but 2 steps
VarOwnerKept: check { always no V & W } for 2 but 3 steps
VarOwnerFree: run { some V and after (no V and some W) } for 2 but 2 steps
FieldFactLater: run { no X and after (some X and no g) } for 2 but 2 steps
FieldFactKept: check { always (all x: X | some x.g) } for 2 but 3 steps
