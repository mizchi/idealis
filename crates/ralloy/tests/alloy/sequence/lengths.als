-- `exactly N steps` and `L..N steps` (issue #204). A lasso of fewer states
-- is one of N states unrolled, so Alloy's answers follow N alone.
var sig X {}
OneStep: check { always (some X implies always some X) } for 2 but 1 steps
TwoSteps: check { always (some X implies always some X) } for 2 but 2 steps
ThreeToThree: check { always (some X implies always some X) } for 2 but 3..3 steps
ExactlyThree: check { always (some X implies always some X) } for 2 but exactly 3 steps
TwoToFive: check { always (some X implies always some X) } for 2 but 2..5 steps
ExactlyOne: check { always (some X implies always some X) } for 2 but exactly 1 steps
OneToOne: check { always (some X implies always some X) } for 2 but 1..1 steps
ConstantLong: run { always no X } for 2 but 4..5 steps
NeedsThreeStates: run { no X ; some X ; no X ; some X } for 2 but exactly 2 steps
NeedsThreeStatesRange: run { no X ; (some X and after always no X) } for 3..4 steps
NeedsFourStates: run { no X ; (one X and after (no X and after always some X)) } for 2 but 1..3 steps
WithoutBut: run { no X ; some X } for 2..3 steps
