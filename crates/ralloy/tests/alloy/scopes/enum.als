enum Color { Red, Green }
sig Light { color: one Color }
TwoColors: run { some disj a, b: Light | a.color != b.color } for 2 Light, 0 Int
ThreeLights: run { some disj a, b, c: Light | a in Light } for 2 Light, 0 Int
