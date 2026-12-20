enum Color { Red, Green, Blue }
sig Light { c: one Color }
FirstIsRed: check { first = Red } for 2 Light, 0 Int
FirstIsGreen: check { first = Green } for 2 Light, 0 Int
NextChain: check { Red.next = Green and Green.next = Blue and no Blue.next } for 2 Light, 0 Int
LastIsBlue: check { last = Blue } for 2 Light, 0 Int
PrevChain: check { Blue.prev = Green and no Red.prev } for 2 Light, 0 Int
Nexts: check { nexts[Red] = Green + Blue and prevs[Blue] = Red + Green and no nexts[Blue] } for 2 Light, 0 Int
Compare: check { lt[Red, Blue] and not lt[Blue, Red] and lte[Red, Red] and gt[Blue, Green] and gte[Blue, Blue] } for 2 Light, 0 Int
LargerSmaller: check { larger[Red, Green] = Green and smaller[Red, Green] = Red } for 2 Light, 0 Int
MaxMin: check { max[Red + Blue] = Blue and min[Green + Blue] = Green } for 2 Light, 0 Int
NextOfLight: run { some l: Light | l.c.next = Blue } for 2 Light, 0 Int
NoNextOfBlueLight: run { some l: Light | l.c = Blue and some l.c.next } for 2 Light, 0 Int
