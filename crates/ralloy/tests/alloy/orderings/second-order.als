-- A second total order over the same signature is not fixed: it may
-- differ from the first (#206).
open util/ordering[R]
sig R {}
one sig Alt { af: set R, an: R -> R } { pred/totalOrder[R, af, an] }
SecondOrderDiffers: run { Alt.af != first } for 3
SecondOrderSame: run { Alt.af = first and Alt.an = next } for 3
SecondOrderReversed: run { Alt.an = ~next } for 3
SecondOrderTotal: check { all a, b: R | a = b or a in b.^(Alt.an) or b in a.^(Alt.an) } for 3
