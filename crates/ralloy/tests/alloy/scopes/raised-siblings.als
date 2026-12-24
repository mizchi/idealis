-- The raised parent holds only its exact children, and a sibling without an
-- exact count gets no room (ScopeComputer.computeLowerBound).
sig P {}
sig C extends P {}
sig D extends P {}
SiblingEmpty: run { #C = 2 and #D = 0 } for 1 but exactly 2 C, 3 D
SiblingNoRoom: run { #D = 1 } for 1 but exactly 2 C, 3 D
ParentRaised: run { #P = 2 } for 1 but exactly 2 C, 3 D
