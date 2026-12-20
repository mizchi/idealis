-- `one`, `lone` and `some` on a var signature hold in every state, and its
-- scope still bounds the atoms it ever holds (issue #207).
one var sig O {}
lone var sig L {}
some var sig M {}
OneChanges: run { O != O' } for 3 but 3 steps
OneAlways: check { always one O } for 3 but 3 steps
OneThreeInTurn: run { O != O' and after (O != O' and after O != O') and no O & O'' } for 3 but 3 steps
OneFourInTurn: run { O != O' and after (O != O' and after (O != O' and no O & O'')) and no O & O'' and no O & O''' and no O' & O''' } for 3 but 4 steps
OneScoped: run { O != O' } for 3 but 1 O, 3 steps
LoneEmpties: run { some L and after no L } for 3 but 3 steps
LoneAlways: check { always lone L } for 3 but 3 steps
SomeAlways: check { always some M } for 3 but 3 steps
SomeChanges: run { M != M' } for 3 but 3 steps
SomeTwoInOne: run { always #M = 2 } for 3 but 1 M, 3 steps
