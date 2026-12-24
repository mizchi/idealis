-- A subset signature takes its parent's scope after the parent is raised
-- for an exact child, and a `lone` subset stays at one atom (CodeRabbit on
-- #414).
sig P {}
sig C extends P {}
sig S in P {}
sig T in S {}
lone sig L in P {}
FullSubset: run { S = P } for 1 but exactly 2 C
FullNested: run { T = P } for 1 but exactly 2 C
TwoInSubset: run { #S = 2 } for 1 but exactly 2 C
LoneCap: run { #L = 2 } for 1 but exactly 2 C
SubsetBound: check { #S <= 1 } for 1 but exactly 2 C
