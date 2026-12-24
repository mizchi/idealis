-- util/ordering makes its child signature exact, and the child raises its
-- parent (ScopeComputer.computeLowerBound, additionalExactScopes).
open util/ordering[C]
sig P {}
sig C extends P {}
ChildFills: run { #C = 2 } for 1 but 2 C
ParentRaised: run { #P = 2 } for 1 but 2 C
