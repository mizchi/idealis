-- A static child with an exact count raises its var parent's scope
-- (ScopeComputer.computeLowerBound, CodeRabbit on #414).
var sig P {}
sig C extends P {}
ChildFills: run { #C = 2 } for 1 but exactly 2 C, 2 steps
ParentRaised: run { always #P = 2 } for 1 but exactly 2 C, 2 steps
ParentNoMore: run { eventually #P = 3 } for 1 but exactly 2 C, 2 steps
