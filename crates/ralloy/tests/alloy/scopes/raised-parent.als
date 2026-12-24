-- A child with an exact count raises its parent's scope instead of being
-- cut down to it (ScopeComputer.computeLowerBound, CodeRabbit on #414).
sig P {}
sig C extends P {}
abstract sig Q {}
sig D extends Q {}
sig E extends Q {}
ChildFills: run { #C = 2 } for 1 but exactly 2 C
ParentRaised: run { #P = 2 } for 1 but exactly 2 C
AbstractChildFills: run { #D = 2 } for 1 but exactly 2 D
AbstractNoRoom: run { #Q = 3 } for 1 but exactly 2 D
