-- A var child of a static abstract parent: Alloy calls the var redundant,
-- since the parent and the static sibling fix it (issue #207).
abstract sig A {}
var sig B extends A {}
sig C extends A {}
Covered: check { always (A = B + C) } for 3 but 3 steps
BCanVanish: run { some B and after no B } for 3 but 3 steps
AShrinks: run { #A = 2 and after #A = 1 } for 3 but 3 steps
