enum Signal { Green, Yellow, Red }
sig Light { cur: one Signal, upcoming: one Signal }
fact { all l: Light | l.upcoming = (l.cur = last implies first else l.cur.next) }
RedThenGreen: check { all l: Light | l.cur = Red implies l.upcoming = Green } for 3 Light, 0 Int
GreenThenYellow: check { all l: Light | l.cur = Green implies l.upcoming = Yellow } for 3 Light, 0 Int
YellowThenGreen: run { some l: Light | l.cur = Yellow and l.upcoming = Green } for 3 Light, 0 Int
Cycle: run { some disj a, b, c: Light | a.upcoming = b.cur and b.upcoming = c.cur and c.upcoming = a.cur } for 3 Light, 0 Int
