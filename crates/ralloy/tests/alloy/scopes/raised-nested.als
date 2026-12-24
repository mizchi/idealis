-- A child without an exact count passes up what its exact children need
-- (ScopeComputer.computeLowerBound).
sig P {}
sig C extends P {}
sig D extends C {}
GrandparentRaised: run { #P = 2 } for 1 but exactly 2 D
GrandparentNoMore: run { #P = 3 } for 1 but exactly 2 D
ParentRaised: run { #C = 2 } for 1 but exactly 2 D
