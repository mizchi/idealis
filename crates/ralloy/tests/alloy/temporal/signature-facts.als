-- In a temporal model a signature fact holds in every state, and a fact
-- only in the first (TranslateAlloyToKodkod).
sig S { var g: set S } { some g }
sig R { var k: set R }
fact { all r: R | some r.k }
SignatureFactLater: run { some S and after no g } for 2 but 2 steps
SignatureFactKept: check { always (all s: S | some s.g) } for 2 but 3 steps
FactOnlyFirst: run { some R and after no k } for 2 but 2 steps
