-- `a ; b` is `a and after b` (Alloy.cup: TRCSEQ, issue #204). It is the
-- lowest operator and groups to the right; `after` binds tighter; a
-- quantifier's bar body ends before it; in a block it joins only the next
-- formula.
var sig X {}
var sig Y {}
RightAssoc: check { (no X ; some X ; no X) implies after after no X } for 2 but 4 steps
NotLeftAssoc: check { (no X ; some X ; no X) implies after no X } for 2 but 4 steps
BelowOr: check { (no X or some Y ; some X) implies after some X } for 2 but 4 steps
BelowImplies: check { (no X implies some Y ; some X) implies after some X } for 2 but 4 steps
BelowIff: check { (no X iff some Y ; some X) implies after some X } for 2 but 4 steps
InBarBody: check { (no X and (all x: X | x in Y ; no X)) implies after no X } for 2 but 4 steps
InBlockBody: check { (some X and (all x: X { x in Y ; no X })) implies after no X } for 2 but 4 steps
LetBody: check { (let s = X | s in Y ; no X) implies after no X } for 2 but 4 steps
AfterBindsTighter: run { after no X ; some X } for 2 but 4 steps
NotBindsTighter: check { (not some X ; some X) implies (no X and after some X) } for 2 but 4 steps
BlockRest: check { { no X ; some X  no Y } implies no Y } for 2 but 4 steps
BlockRestAfter: check { { no X ; some X  no Y } implies after no Y } for 2 but 4 steps
InsideAlways: check { always (some X ; no X) implies after no X } for 2 but 4 steps
InsideEventually: run { eventually (some X ; no X) and no X } for 2 but 4 steps
Satisfiable: run { no X ; some X ; no X } for 2 but 4 steps
