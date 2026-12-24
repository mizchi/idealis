-- A range over var signatures holds in every state (TranslateAlloyToKodkod,
-- CodeRabbit on #414).
one sig S { f: set (V - W) }
var sig V {}
var sig W in V {}
RangeLater: run { some f and no W and after (W = V) } for 1 but 0 Int, 2 steps
RangeFirst: run { some f and W = V } for 1 but 0 Int, 2 steps
RangeKept: check { always (S.f in V - W) } for 2 but 0 Int, 3 steps
RangeStays: run { some f and after some f } for 2 but 0 Int, 2 steps
