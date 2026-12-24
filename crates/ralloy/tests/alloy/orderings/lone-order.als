-- A total order inside a lone signature holds only when it has an atom:
-- SAT leaves it free (#206).
sig Q {}
lone sig Maybe { mf: set Q, mn: Q -> Q } { pred/totalOrder[Q, mf, mn] }
NoMaybe: run { no Maybe } for 3 but exactly 3 Q
SomeMaybe: run { some Maybe and some Maybe.mn } for 3 but exactly 3 Q
MaybeChain: check { some Maybe implies Q in Maybe.mf.*(Maybe.mn) } for 3 but exactly 3 Q
