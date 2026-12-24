-- A field range ralloy does not encode directly holds in every state, for
-- the owners of that state (TranslateAlloyToKodkod, CodeRabbit on #414).
var sig V { var f: one (T + U) }
sig T {}
sig U {}
var sig X { h: one (T + U) }
VarFieldLater: run { no V and after (some V and no f) } for 1 but 0 Int, 2 steps
VarFieldFirst: run { some V and no f } for 1 but 0 Int, 2 steps
VarFieldKept: check { always (all v: V | one v.f) } for 2 but 0 Int, 3 steps
VarFieldLeaves: run { some f and after (no V and some T) } for 2 but 0 Int, 2 steps
StaticFieldLater: run { no X and after (some X and no h) } for 1 but 0 Int, 2 steps
StaticFieldKept: check { always (all x: X | one x.h) } for 2 but 0 Int, 3 steps
