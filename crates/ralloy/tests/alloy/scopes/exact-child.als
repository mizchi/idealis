sig Light {}
abstract sig Part {}
sig Bolt extends Part {}
TwoBolts: run { some disj x, y: Bolt | x in Bolt } for 2 Light, exactly 2 Bolt, 0 Int
ThreeParts: run { some disj x, y, z: Part | x in Part } for 2 Light, exactly 2 Bolt, 0 Int
LightsStayBounded: run { some disj a, b, c: Light | a in Light } for 2 Light, exactly 2 Bolt, 0 Int
