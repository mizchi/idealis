# partition-repair profile (issue #287)

`examples/model-patterns/subscriptions/partition-repair.ideal` took about
7 min 47 s under `--checker all`. This experiment finds where the time goes
and checks a fix against verdicts, coverage and the rest of the corpus.

## Plan (fixed before measuring)

Binary: `crates/idealis-check/target/release/idealis-check`, built with
`cargo build --release --locked` from the commit under test. One run at a
time on an otherwise idle machine; wall time from `time.perf_counter`.

1. Per checker and per question: `idealis-check MODEL --checker C --question Q`
   for C in reference, explicit, sat, rprob and every question the model
   reports (`--checker all` output lists them). One run each, default budget.
   Record wall seconds, verdict, coverage and diagnostics in `timings.tsv`.
   Also one `--checker all` run, which is the number the issue quotes.
2. Inside the slowest checker/question: a macOS `sample` profile (1 ms
   interval) of one run, folded into the top functions by self and
   inclusive samples. The split asked for is parsing/type-check/lowering,
   state generation, invariant evaluation, and for explicit the rtlc
   compile vs search. If the profile does not separate them, add timers.
3. Explicit answers `unknown` (budget) on the two Plan questions: their
   share of explicit's time is read from step 1.

Acceptance for a fix, decided now:

- `--checker all` JSON of this model before and after: identical verdict,
  coverage and diagnostics for every question and checker (compared with
  `timings.py answers`). A budget-limited `unknown` that changes is reported.
- `verdicts.py record` over the default corpus, `compare` against
  the baseline (see changed conditions): 0 differences.
- Corpus timing: every model under `examples/` and `fixtures/` with
  `--checker all`, before and after in turn per model (`timings.py corpus`). A model
  more than 5% and more than 0.2 s slower is reported. Models under 0.2 s
  are noise at this resolution.

## Changed conditions

1. The machine was not idle during the first measurements (load average
   20 to 30 on 12 cores, other agents building and checking). The corpus
   timing therefore runs both binaries on each model in turn instead of
   two sequential passes, so that both see the same load. The disk also
   filled up for a while during the first pass; those timings are
   discarded.
2. The first pass ran on f1e4db445. The branch then merged origin/main
   (#290: rtlc `equal` charges work; #296: `scope steps` counts
   transitions) and #309 (`fix/equal-work-charge`), and a second pass ran
   on fde89a40e. That pass was cut short when the session stopped, and
   main moved again. Every number below is from the third pass, on
   6bf5ef95b (before, with #309 merged) and 6bf5ef95b plus the fix
   (after).
3. The verdict baseline is now `evals/runs/0284-sat-steps-baseline/verdicts.json`.
4. Added to step 2: the rtlc work of each explicit question against the
   500M default budget, from `SafetyResult.work`, because the two Fetch
   transition questions used 449M and 476M of it after #309.

## Results (third pass)

Raw outputs are in [`evals/runs/0287-partition-repair/`](../../runs/0287-partition-repair/).
The load average was 3 to 26 during the pass (other agents), so wall times
are indicative; rtlc work is deterministic.

### Where the time went

Reference, SAT and rprob answer every question in under 1.4 s each (the SAT runs after the fix were slower under load; `hyperfine` on one SAT question gives 394 ms before and 360 ms after). The
explicit checker took 890.6 s of the per-question total (9.5 s after) and 719 s of the
`--checker all` run. Lowering takes under 0.3 ms and rtlc compile under
10 ms per question; the search is the rest.

The rtlc coverage counters (`probe ... cov`) attribute 444,447,103 of the
449,084,305 work of `FetchAddsOnlyTheChosenRow` (99%) to the `plan` action.
`plan` computes `captured.closure(dependencies)`, which the TLA+ lowering
writes as a chain of LET levels `rows_k == rows_{k-1} \cup (rows_{k-1} ;
rows_{k-1})`. The join reads `rows_{k-1}` once per element, and rtlc keeps
no value of a LET without arguments or captures that reads the state (plan
0136, candidate 9), so each level evaluates the previous one about
`|rows| + 2` times: exponential in the number of levels. `reachableFrom`
has the same shape, with ten levels (one per atom of the model). A
`sample` profile of the before binary showed nested `eval_reference` /
`eval_comprehension` frames under `visit_branch` for the same chain.

### Fix

Each level binds the previous one once, `UNION {L \cup J(L) : L \in
{rows_{k-1}}}`, so it is evaluated once per level. Same TLA+ value; the
lowering changes only for `closure` and `reachableFrom`.

### Explicit work per question (500M default budget)

| question                             |                before |     after |
| ------------------------------------ | --------------------: | --------: |
| PublishedCutIncludesDependencies     |           222,767,472 | 2,170,995 |
| PlanContainsOnlyMissingPrerequisites | 500,000,000 (bounded) | 2,386,870 |
| RetryCanWaitForReconnection          |           222,758,752 | 2,162,275 |
| ExpiryHasAMissingPrerequisite        |           222,758,832 | 2,162,355 |
| AwaitingOrder                        |            16,610,532 |   166,146 |
| PlanFindsEveryMissingPrerequisite    | 500,000,000 (bounded) | 9,111,575 |
| FetchAddsOnlyTheChosenRow            |           449,084,305 | 7,891,348 |
| FetchReducesOutstandingDependencies  |           475,943,953 | 8,071,188 |
| Declarations                         |           222,756,208 | 2,159,731 |

The largest question now uses 1.8% of the default budget.

### Wall time

`--checker all` on partition-repair: 718.6 s before, 6.8 s after (this
pass); 294.9 s and 4.8 s in the cut-short second pass at lower load.

### Answers

`--checker all` of partition-repair: 46 of 48 answers identical. The two
that change are the explicit answers that stopped at the work budget:
`PlanContainsOnlyMissingPrerequisites` and
`PlanFindsEveryMissingPrerequisite` go from `unknown` (budget) to `holds`,
as reference, SAT and rprob answer.

`verdicts.py` before vs after over 373 models: 22 differences in three
models, all explicit answers that become definite and agree with the
reference checker, with no other checker's answer or IR digest changed.

- partition-repair: the two answers above.
- partition-snapshot: 9 explicit `unknown` (budget) answers become
  `holds` / `reachable`.
- receipt-frontier: the recorder timed out at 600 s before (no answers);
  after, all 10 questions are answered and explicit agrees with reference.

Against the 0284 baseline the same 22 differences, plus 15 models that the
baseline does not have.

### Corpus

320 models under `examples/` and `fixtures/`, both binaries in turn: total
2958.6 s before, 952.5 s after. The pass flagged 8 models as more than 5%
and 0.2 s slower; none of them uses `closure` or `reachableFrom`, so their
lowering is unchanged. Re-measured with `hyperfine` (3 to 6 runs each,
lower load), all 8 are within 10 ms or 1% of before (or faster), so the
flags were load. partition-snapshot takes the same time (303.5 s vs
306.3 s) and answers 9 more questions; receipt-frontier goes from 1137.5 s
to 58.3 s; replay-window-snapshot from 93.4 s to 13.1 s and replay-window from 108.3 s to 23.1 s.

### What is left

The after profile of partition-repair is 61% explicit and 32% SAT; in
explicit, `Arena::rank` / `Arena::total` (ordering of intermediate values,
#212) lead the self time. Not changed here.

## Follow-up after the review of #329

### Plan (fixed before measuring, committed before the results)

Before: `origin/main` at 4435c486f (#329 merged). After: the same commit plus
the level bound by the relation's atoms (`graph_atoms`) and the doubling form
of `reachableFrom` above 32 levels. Both built with
`cargo build --release --locked`. The machine is shared with other agents
(load average about 38 when this plan was written), so wall times are paired
per model and only indicative; rtlc work is deterministic.

1. `tla-digest` (this directory) on every model under `examples/`,
   `fixtures/`, `spec/` and `evals/experiments/ideal-clarity/`, built on
   6bf5ef95b (before #329), on 4435c486f and on the change. The models whose
   lowering differs are the only ones whose explicit answers or work can
   change. A question whose lowering differs and that does not use
   `closure` or `reachableFrom` is reported.
2. `timings.py corpus` on the models from step 1 whose lowering differs
   between 4435c486f and the change, both binaries in turn. A model more than
   5% and more than 0.2 s slower is reported.
3. `probe` work for the partition-repair questions against the table above.
4. `verdicts.py record` with the after binary, `compare` against the 0284
   baseline and against `verdicts-after.json` of the first part. Acceptance:
   0 differences against `verdicts-after.json` except for models that it does
   not have; every difference is listed.
