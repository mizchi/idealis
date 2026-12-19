sig Component {}
abstract sig Capability {}
one sig Read, Write extends Capability {}
Repro: run { some Component } for 2 Component
BothCapabilities: run { Capability = Read + Write } for 2 Component, 0 Int
NoOtherCapability: run { some c: Capability | c not in Read + Write } for 2 Component, 0 Int
ThreeComponents: run { some disj a, b, c: Component | a in Component } for 2 Component, 0 Int
