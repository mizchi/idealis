-- The scope of a var signature bounds the atoms it ever holds, not only
-- the atoms of each state (BoundsComputer, issue #207). `univ` is the
-- atoms of the current state, so the atoms are named in turn.
var sig V {}
Swap: run { one V and V != V' and after one V } for 3 but 1 V, 3 steps
SwapWithTwo: run { one V and V != V' and after one V } for 3 but 2 V, 3 steps
ThreeInTurnWithThree: run { one V and V != V' and after (one V and V != V' and after one V) and no V & V'' } for 3 V, 3 steps
ThreeInTurnWithTwo: run { one V and V != V' and after (one V and V != V' and after one V) and no V & V'' } for 3 but 2 V, 3 steps
var sig W in V {}
SubsetGrows: run { no W and after some W } for 3 but 3 steps
SubsetLeaves: run { some W and after (no V) } for 3 but 3 steps
SubsetStaysIn: check { always (W in V) } for 3 but 3 steps
