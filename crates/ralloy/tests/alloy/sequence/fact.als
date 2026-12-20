-- `;` in a fact and a pred body (issue #204).
var sig X {}
fact { no X ; some X }
pred grow { no X ; some X ; X in X' }
Starts: check { no X } for 2 but 3 steps
Next: check { after some X } for 2 but 3 steps
Later: check { after after some X } for 2 but 3 steps
GrowsLater: check { grow implies after after (X in X') } for 2 but 3 steps
NotAtSecond: check { grow implies after (X in X') } for 2 but 3 steps
GrowsEmpty: run { grow and after after no X } for 2 but 3 steps
