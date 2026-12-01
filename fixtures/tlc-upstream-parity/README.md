# TLC model regression fixtures

The inputs are from [TLC v1.7.4 test-model](https://github.com/tlaplus/tlaplus/tree/5a47802b5c391f59ecdd44117981f4ff8c0656ba/tlatools/org.lamport.tlatools/test-model). See the accompanying upstream MIT license. The results were observed using TLC's published 1.7.4 jar in the [upstream audit](https://github.com/mizchi/idealis/actions/runs/46688018215).

| Configuration | Verdict | Distinct | Generated |
| --- | --- | ---: | ---: |
| `AssignmentNext.cfg` | Complete | 2 | 3 |
| `MinimalSetOfInitStates.cfg` | Complete | 6 | 14 |
| `MinimalSetOfNextStates.cfg` | Complete | 7 | 57 |
| `suite/test55.cfg` | Complete | 2 | 3 |
