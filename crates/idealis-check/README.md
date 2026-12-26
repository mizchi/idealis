# idealis-check

For a model with `entity` definitions, `idealis-check generate <model> glossary`
exports the checked names and default definitions as a flat JSON object.
`idealis-check generate <model> glossary-localized` exports all available definitions
keyed by entity and language, using `default` for untagged text. Both commands
read model source or JSON IR. The [bank model](../../fixtures/rcheck/bank.ideal) generates
both language bindings. Its [snapshot sequence](../../fixtures/rcheck/bank.trace.json)
can be replayed against the Rust and TypeScript drivers using
`just idealis-check-test` and `just idealis-check-typescript`.

### Bind model declarations to a domain dictionary

The specification names the model; the model and its composition never name
the specification (#326). A term binds itself to a declaration with
`model = [{ path: "examples/.../system.ideal", name: "activeMembers" }]` in a
`vocabulary` or `specification` written in a `.spec.ideal` file. The path is
relative to the working directory, as for claims. A JSON dictionary, with an
`id` and a `terms` array whose entries have an `id`, a `kind`, and `name` and
`definition` maps keyed by language, is also read, without bindings.
Supported kinds are `entity` (an atom sort or enum), `state`, `relation`
(fixed), `action`, and `check`.

`idealis-check generate MODEL dictionary --spec FILE.spec.ideal` emits the
terms with the linked names they bind in that model: a binding to a component
file names the declaration in every instance of it. A binding to a name the
model lacks, or to a declaration of another kind, fails. `generate MODEL
source-view --spec FILE` adds the dictionary, the domains and the instances'
contexts to the view.
[Library and membership example](../../examples/model-patterns/library-membership/README.md)

One entry point for the questions of an [rmodel](../idealis-model) model: its
`invariant` and `reachable` checks and the built-in `Declarations`
multiplicity check. Each registered checker declares, per question, whether
it answers completely, within a bound, or not at all:

| checker     | answers                                                           | coverage                                                                                                                                                                                                                      |
| ----------- | ----------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `reference` | the reference evaluator, the semantics' source of truth           | complete, when every relation without a fixed initial value has at most 20 possible tuples (`--limit pairs`) and no formula tests more than 2^24 conditions per evaluation (`--limit tests`); else bounded by `steps` (below) |
| `explicit`  | rtlc on the TLA+ lowering                                         | complete; else bounded by `steps` (below)                                                                                                                                                                                     |
| `sat`       | ralloy's SAT on the Alloy lowering                                | bounded by the model's `steps`                                                                                                                                                                                                |
| `rprob`     | bitset search for finite state, transition and temporal questions | complete within its supported model sizes and expressions; else bounded by `steps` (below)                                                                                                                                    |

```sh
idealis-check --help                          # inputs, commands, and generation targets
idealis-check model.ideal                    # auto: the first complete checker
idealis-check model.ideal --checker all      # every checker, and whether they disagree
idealis-check model.ideal --checker sat --question Safe
idealis-check model.ideal --checker rprob --question Safe --expect holds
```

Answers are `holds`, `violated`, `reachable`, `unreachable`, `empty`,
`unknown` (incomplete coverage) or `error`, with the coverage and, for a
violation or a reachable state, the shortest depth. An `error` answer
covers nothing: its coverage is `{"kind":"none"}`, whatever the checker
declares, as for a `skipped` question. A bounded `holds` is not
a proof, `empty` is not a pass, and `unknown` is never read as either. The
command exits 1 when two definite answers disagree.
`steps` counts transitions from the initial state in every checker. A
violation after eight operations falls within `scope steps = 8`.

The reference, explicit and rprob checkers search every reachable state
first, and `steps` does not change an answer that search settles: a
witness deeper than `steps` is still `violated` or `reachable` with
complete coverage. When the search ends `unknown` (a state leaves the
integer scope, an update breaks a declaration, or the budget runs out),
a model with `scope steps = N` is answered again over the traces of at
most N transitions. `holds` or `unreachable` then comes with
`{"kind":"bounded","steps":N}`, and only when every state within the
bound stays in the integer scope and keeps its declarations, and the
search examined all of them within the budget; otherwise the answer stays
`unknown` with its diagnostics. This applies to invariants, reachability,
transition properties and `Declarations`. Temporal properties are about
whole runs, so a prefix does not answer them: they keep their complete
answer or `unknown`. The bounded fallback is not a `definite` answer, so
it neither fails an expectation nor passes one (exit 3 when no answer is
definite). `--sat-steps N` replaces `steps` for this bound too.

Rust hosts can call `idealis_check::check_with` with an ordered slice of
`&dyn Checker` values. Include the built-in checkers you want or supply
your own. `auto` selects the first checker that declares complete coverage,
then the first supported checker if none declares it. Each checker can
decline a question or return `unknown` with a budget diagnostic.
Answer metadata is checked against the declared coverage and question.
Comparisons use the bound of each answer, counting its initial state.
`idealis_check::check` and the CLI use the built-in registry.

The kernel JSON IR currently accepts version 1. Incompatible versions
are diagnosed by version before decoding their fields or opcodes. For
supported versions, unknown fields and opcodes are rejected and the
decoded model is type-checked. An assigned value that reads `x'` of an
included update has the assigned value in its place as `value`, and `x'` by
name as `named` (#410). A reader that runs the step uses `value`; the type
checker reads `named` and refuses an IR where the two disagree.
A transition has one `formula` for the steps it judges. Where it reads a
result and the alternatives of the behavior return different values, it has
`formulas` instead, one for each of its `actions`, in their order (#409).
A frozen early Pkl IR exercises compatibility
with a checked source model and a replayed witness.
[Compatibility fixture](../../fixtures/rcheck/ir-compat/README.md)

## Exchange evidence with an external checker

```sh
idealis-check checker-request fixtures/rcheck/external/panel.ideal CanOpen > request.json
python3 -B tests/idealis-check/external-panel.py < request.json > reply.json
idealis-check checker-verify request.json reply.json
```

The version 1 request contains the checked JSON `ir`, a `question`
with its name and kind, and the search `budget`. Each reply provides
`version: 1`, the request's `requestId`, and a `verdict`. The identifier
binds the IR, question, and budget. An adapter can return `unsupported`
or `error` with a reason. Other verdicts declare `coverage` as
`{"kind":"complete"}` or `{"kind":"bounded","steps":N}`, where N counts
transitions: a witness of at most N commands lies within the bound.

A `reachable` or `violated` reply supplies a `witness` with `config`,
`initial`, `commands`, and `finalState`. The verifier replays the commands
and checks that the final state or last edge establishes the requested
result for a finite question.

A temporal `violated` reply additionally supplies `witness.loopStart`, the
zero-based index of the state where the cycle begins. The last command closes
the loop, and `finalState` repeats the state at `loopStart`. Use JSON `null`
for a stuttering edge. A bound of `steps: N` counts the commands of the prefix
and one copy of the cycle, the closing one included; this equals the state
slots, including the initial state and excluding the repeated closing state. The verifier checks the replay, the fairness of the
repeated cycle, and the violation of the requested `eventually` or `leads_to`
property. The `trace` from `idealis-check witness` has the same witness shape.

Exit 0 means the supplied witness was verified. Reported verdicts such as
`holds`, `unreachable`, `empty`, `unknown` and `unsupported` exit 3. A temporal
witness the verifier cannot finish within `budget.work` also exits 3 with a
`verificationReason`. A failed checker, invalid reply, or invalid witness
exits 2. Coverage remains the adapter's declaration.

The sample Python checker provides a separately implemented explorer for
one Boolean state variable.

## Follow a rule to its checks and back

```sh
idealis-check traceability spec/rmodel-design.json --rule RMODEL-RECEIPT-IMMUTABILITY \
  --document spec/rmodel-design.md
idealis-check traceability spec/rmodel-design.json \
  --check spec/models/checker-comparison.ideal ReceivedResultStays \
  --document spec/rmodel-design.md
```

Pass an idealis-spec JSON module with a `spec` property, as produced by
`pkl eval -f json`. A handwritten module can omit lists whose Pkl default
is empty. `--rule` runs the rule's claims and linked clauses. `--check`
finds claims by their exact model path and check name in the specification.
Both return the rule text, expected
verdict, and current evidence, including replayable witnesses when found. Claim
model paths are relative to the working directory or the supplied `--root`.
`--document` resolves the heading line in the rendered Markdown and checks its
rule text against the specification.

Exit 0 indicates that every selected claim matched. Exit 1 means a definite
mismatch. Exit 2 reports an invalid input or link. Exit 3 means the rule or check
has no link, or a search was inconclusive. `--max-states` sets a budget per
claim. The result tracks correspondence to named checks and the current model
verdict. Use the idealis-spec review workflow to assess whether a natural-language
sentence and its formal check express the same requirement.

### Find users of a state variable

```sh
dir=examples/model-patterns/library-membership
spec_json=$(mktemp)
pkl eval -f json "$dir/spec.pkl" > "$spec_json"
idealis-check impact "$dir/notification.project.ideal" knownActiveMembers \
  --spec "$spec_json" --root "$dir"
rm "$spec_json"
```

`impact` accepts model source or a project manifest. Query the linked state
name after port resolution. The report includes source locations for actions
that read or write the state, named derived expressions that read it, and
checks that read it or refer to an affected action through `on` or fairness.
`reads` and `viaActions` distinguish the reasons a check appears.

With `--spec`, the report also lists linked rule IDs and any implementation
and test links declared for the model as a whole. Relative model paths in the
specification use `--root`, which defaults to the current directory. Static
references identify review candidates. Run the relevant checks and replay
against the implementation to establish behavioral impact.

## Check an expected verdict in CI

```sh
idealis-check fixtures/rcheck/autosave.ideal --question FinishDoesNotEdit --expect holds
```

For SAT, use `--sat-steps N` to set the trace bound for this run. The
bound counts transitions, as in the other checkers; the Alloy lowering
asks for N + 1 states, since Alloy's `N steps` counts the states of a
trace, the initial one included. Without the flag, the SAT backend uses a
model's legacy `scope steps = N` when present, or four transitions by
default. SAT reports the effective bound in its coverage and supports
bounds from 1 through 31 (ralloy and Alloy take at most 32 states). For reachability, SAT distinguishes
an empty initial state space from an unreachable goal. It checks for an
initial state with the remaining work budget when the goal has no witness.
If the budget runs out during this check, the result is `unknown`.

`--expect` takes `holds`, `violated`, `reachable`, or `unreachable` and
requires `--question`. The command continues to print the usual JSON
report. Its exit status is:

| Status | Meaning                                                                                                         |
| ------ | --------------------------------------------------------------------------------------------------------------- |
| 0      | At least one definitive answer matches.                                                                         |
| 1      | A definitive answer differs, the model has no initial state in a complete search, or the checkers disagree.     |
| 2      | Invalid input, an unsupported checker selection, or a checker failure.                                          |
| 3      | There is no definitive answer, for example because of a budget limit or a bounded search that found no witness. |

`holds` and `unreachable` require complete coverage. An actual violation
or reachable state can satisfy its expectation within a bound. With
`--checker all`, other results may be inconclusive or unsupported. An
error, disagreement, or different definitive answer still fails the check.
Without `--expect`, use the JSON verdict to interpret a completed command.

### Check every configuration of a model

A model can declare several check configurations, like a TLA+ module with
several `.cfg` files. Each `config` pins `rel` values, replaces the scope,
and can override a property's expected verdict:

```text
config naive  { atomic = false, cap = 1, scope Handler = 2, Int = 0..3 } expect { NoOverDelivery violated }
config atomic { atomic = true,  cap = 1, scope Handler = 2, Int = 0..3 }
```

```sh
idealis-check fixtures/configs/frequency-cap.ideal
idealis-check fixtures/configs/frequency-cap.ideal --config atomic
```

The plain run checks every property in every config. Each report carries
a `config` field, and the run exits 1 when any config contradicts its
expectations. Reports for a model without configs have no `config` field.
`--config NAME` checks one config. `capabilities`, `witness`,
`witness-step`, `dead-code`, `generate`, `validate` and `observation-pair`
require `--config` for a model with configs. `generate ir --config NAME`
writes the config as a model without configs; the IR has no configs and
keeps the config's expected verdicts in `expectations`. `generate … rust --config NAME`
embeds the whole source, and its `conformance()` checks the selected config.
The generated types also serve every other config whose scope gives the sigs
the same atoms: `CONFIGS` lists them, and `conformance_in(config, budget)`
checks any of them, so a test can run a normal config and a broken variant
from one file. A config outside `CONFIGS` gives a report with status `error`,
not a match. `generate … rust` without `--config` works when every config has
the same types, and then has `conformance_in` but no `conformance()`; when
the atoms differ, as for `scope Handler = 2` and `= 3`, it fails and asks for
`--config` (#315). In bindings with `CONFIGS`, a sort named `CONFIGS` or
`conformance_in` gets the Rust type `__idealis_CONFIGS` or
`__idealis_conformance_in`, so those items keep their meaning; its atoms
keep their names in JSON. Bindings without them keep the sort's name.
`generate` does not take `--config` with `--public`, `branch-map`,
`source-view` or `dictionary`; those targets, like the other commands, refuse
a model with configs.

### Check every model of a file

A file can hold several `model` blocks, as an external specification can hold
several modules. Each model is written `model NAME { … }`, its declarations
inside the braces; nothing follows a model's closing brace but the next model.
The declarations before the first `model` are types (`enum`, `sig`, `record`,
…) that every model of the file shares; a model sees only its own
declarations and the shared types.

```sh
idealis-check fixtures/models/two-lights.ideal
idealis-check fixtures/models/two-lights.ideal --model Steady --config red
```

The plain run checks every model, and in each model every config. Each
report carries a `model` field when the file has several models, and the run
exits 1 when any model contradicts its expectations. A file with one model
keeps its output unchanged, and `--model NAME` must name that model.
`--model NAME` checks one model. In a file with several models, `--config`
and `--question` need `--model`, and every other command that reads a model
(`capabilities`, `witness`, `coverage`, `generate`, …) needs `--model`.
`text-lint`, the specification commands, `component`, `checker-verify` and
`record-itf` refuse `--model`. `--model` selects from the file named on the
command line only, so a file with several models cannot be imported or listed
as a project fragment.

### Measure what the properties pin down

`mutate` changes the model's behaviors and initial state one at a time.
For each changed model (a mutant), it asks every question again and
compares the answers with what each property expects, as a plain run does.
The properties are never changed: they act as the tests.

```sh
idealis-check mutate examples/model-patterns/checkout/checkout.ideal
idealis-check mutate model.ideal --config small --min-score 0.8
```

| Mutant id                        | Change                                                                                                           |
| -------------------------------- | ---------------------------------------------------------------------------------------------------------------- |
| `guard-drop:<action>#<i>`        | Remove guard clause `i` of the behavior                                                                          |
| `guard-negate:<action>#<i>`      | Negate guard clause `i`                                                                                          |
| `compare:<action>#<i>.<n>`       | Flip the `n`th comparison of guard clause `i` (`=`/`!=`, `in`/`not in`, `<`/`<=`, `>`/`>=`)                      |
| `update-drop:<action>.<var>`     | Leave the variable unchanged in the behavior                                                                     |
| `update-drop:<action>.<var>#<i>` | Leave row `i` unchanged, where one step changes several rows of the relation                                     |
| `action-drop:<action>`           | Remove the behavior                                                                                              |
| `compare:<action>.return.<n>`    | Flip the `n`th comparison of what the behavior returns                                                           |
| `return-drop:<action>`           | Return `none`, where the result is `lone T` or `set T`                                                           |
| `return-state:<action>.<var>`    | Read the variable after the step where `return` reads it before (`x`), and before where it reads it after (`x'`) |
| `init-drop:#<i>`                 | Remove initial condition `i`                                                                                     |
| `compare:init#<i>.<n>`           | Flip the `n`th comparison of initial condition `i`                                                               |

Comparisons are numbered in preorder, and those inside an expression count too: an `if` condition, a `select` predicate, or a quantifier's domain, after the comparison that holds them (#370). When a guard clause is a single `=`, `!=`, `in` or `not in` under any `not` (a bare Bool `open` is `open = true`), flipping it negates the clause, so `compare:…#<i>.0` is not made and `guard-negate` stands for it; its inner comparisons keep their numbers. The guard `d in S` that a parameter `d: S` adds is not the behavior's own guard and has no mutants; the clauses keep their positions as ids.

A step that changes several rows of a relation (`count[from] = …`, `count[to] = …`) has a mutant for each row beside the one that drops them all (#422): a property that sees one row does not hide that nothing constrains another. Rows are numbered from 0 in the order the step combines them: those of the included behaviors, then of the alternative, then of the shared update; in one block, the rows outside its conditionals stand where the first of them is. The rows in the arms of an `if` or a `match` are numbered in each arm, and a mutant drops the row with its number from every arm. Another update that reads `count'` reads the rows that are left. The rows are read from the checked form `withoutKeys(r, k1 + k2) + k1 -> e1 + k2 -> e2`, so a model from the IR has the same mutants.

What a behavior returns (#395) is part of the model, so its mutants are judged like the others (#402). A `transition` that reads the result by name judges the value the mutant returns; the property itself stays as written, and an expression in it that merely looks like the returned one keeps its value. A result that no property reads survives as `none` or with a flipped comparison: the properties do not pin it down. Where all alternatives of a behavior return one value, a mutant changes it in all of them, and `<action>` is the behavior's name. Where they return their own (#409), a mutant changes one, and `<action>` is that alternative's. `return-state` is made for the variables the behavior assigns, since the others have one value before and after the step. A result such as `return item` has no mutant. Where a property visits a returned range with `fold`, another value cannot take its place, and the mutants of that result are `unknown`.

`--list` prints the ids alone, without judging them.

A model checked against an implementation can judge its mutants by
conformance instead of by its properties (#316). `idealis_check::mutate::conform`
runs `conform` (or `conform_observed`, given the observed fields) on the
model and then on each mutant, with the same driver:

```rust
let report = idealis_check::mutate::conform(&model, &mut driver, Default::default(), None);
```

The implementation stays the same, so a mutant is `killed` when `conform`
reports `mismatch` or `invalid` (`killedBy` is `conform mismatch`), and
`survived` when it reports `matched`. The results are compared too, so an
implementation that returns the right values kills the mutants of `return`
whether or not a property reads them. `bounded`, `unknown`, `empty` and
`error` leave it `unknown`. The model itself has to match first: otherwise
the status is `baseline-failed`, or `baseline-unknown` when the budget or
the driver stops it. A survivor is a change of the model the
implementation's answers do not show, such as a dropped behavior that is
then never sent.

Each mutant ends as one of:

- `killed`: a definite answer differs from a property's expectation. `killedBy` names the first such property in question order.
- `survived`: every property gets its expected answer. Either no property constrains the change, or the mutant behaves like the model; `mutate` does not tell these apart.
- `unknown`: some property has no definite answer, for example because the search exceeded its budget, and none kills the mutant.
- `invalid`: the mutant does not type-check, for example because a removed behavior is named by fairness.

The score is `killed / (killed + survived)`. `unknown` and `invalid` mutants are left out. If the model itself fails a property, no mutant is run, and the status is `baseline-failed` with exit status 2. If a property of the model itself has no definite answer (the budget ran out or a checker failed), no mutant is run either, and the status is `baseline-unknown` with exit status 3, as a plain run without a definite answer. A checker name that does not exist exits 2 before anything is checked. `--min-score X` exits 1 when the score is below `X`. `--checker` and `--max-states` are the same as in a plain run. A model with configs needs `--config`.

The Lean proofs in [`formal/mutate`](../../formal/mutate/Mutate.lean) cover a transcription of this code. Flipping comparison `n` succeeds exactly when `n` is below the formula's number of comparisons, and swaps that one operator and no other. Every mutant differs from the model, keeps everything but the behaviors and the initial state, and has its own id. The number of mutants is fixed by the guards, comparisons, updates, their rows, returned values and initial conditions, with no mutant of a parameter's domain guard and no `compare` that negates its whole clause. The transcription abstracts each comparison's operands to the formulas they hold, so the proofs cover the comparisons inside expressions as well. A mutant is killed by the first property whose definite answer differs, and only by such a property. It survives exactly when no property kills it or leaves it unsettled. Each mutant is counted once, the score lies between 0 and 1, it is 1 only when nothing survived, and `unknown` and `invalid` mutants do not change it. `just mutate-proof` checks the proofs. The Lean code is not generated from the Rust code; the test `the_mutants_of_the_examples_meet_the_proved_properties` checks the mutant properties on every example model, loaded as the CLI loads it; a file under `examples/` that does not load fails the test unless it is a specification, a component, or a fragment a composition beside it imports (#372). Validation keeps a declaration from being named `init`, the word the ids of initial conditions use, so the ids stay unique for JSON IR too.

This measures the properties against changes of the model. It does not find bugs in an implementation. To measure how well conformance checks tell an implementation from a broken model, see [`idealis mutate`](../../docs/model-mutants.md).

### Indent a model

```sh
idealis-check fmt fixtures/models/two-lights.ideal
idealis-check fmt --check $(git ls-files '*.ideal')
```

`fmt` sets the indentation of each line from its brackets, two spaces a
level, and drops trailing whitespace. A line that continues an expression,
indented deeper than its statement's first line, keeps that distance, so
aligned `if … then … else` chains stay as written; lines inside `"""` stay
untouched. It refuses to write a result whose tokens differ from the source.
`--check` lists the files it would change and exits 1; `-` reads standard
input and writes standard output.

## See available checkers before searching

```sh
idealis-check capabilities examples/model-patterns/autosave/autosave.ideal
idealis-check capabilities examples/model-patterns/stream-terminal/split-terminal.ideal
```

Each entry in `questions` names a question and its kind. Each registered
checker reports `supported` with the coverage it can attempt, or
`unsupported` with the same eligibility reason used by normal checks. Which refusals each checker may give, and which constructs form the core every checker but `sat` answers, is in [the language core and the SAT extension](../../docs/language-core.md); a test fails when a checker refuses an example for a reason it does not list (#323).
Run a supported checker with `idealis-check MODEL --question NAME --checker CHECKER`.

`rprob` in the checker list describes the normal `--checker rprob` check.
The `rprobWitness` field gives the same eligibility for
`idealis-check witness MODEL NAME --checker rprob`, which supplies replay data.
For example, in the split-terminal model rprob can find a finite path to
`ControlAndSecondOvertakeFirst` or check `EndEventuallyFollowsTheSeal`.

`scopeWitness.question` gives the built-in `Scope` diagnostic name.
`scopeWitness.reference` reports support for `idealis-check witness MODEL Scope`.
`scopeWitness.rprob` reports support or the eligibility reason for the same
command with `--checker rprob`. Run either command to find the operation
that would write a value outside the finite scope.

The command loads and type-checks the input and can lower it for eligibility.
It never explores reachable states. Exit 0 means the support report was
produced. Invalid input or an IR with omitted parts exits 2. A supported
checker can still return an empty or incomplete result when run.

## Search budgets and diagnostics

Pass `--max-states N` to set the reference and explicit state budget. The
reference checker counts configurations and initial candidates as well as
reachable states. It binds fixed values from unconditional facts and
initial constraints before enumerating remaining candidates, using the
same initial values as `witness`, `coverage`, and `dead-code`.
Incomplete checks and witnesses can carry a `diagnostics` array.
`budget` names the exhausted resource, `scope_exit` can include the depth
of the shallowest observed exit, and `enumeration_limit` names a relation the
reference checker could not enumerate. `argument_enumeration_limit` names
the operation and sort when one argument is too large to construct.
`condition_limit` names a formula whose quantifiers test more conditions per
evaluation (`conditions`) than the reference evaluator expands. `dead-code` reports the same
reference diagnostics at the top level. A question report also lists
skipped checkers and their reasons in `unsupported`, when applicable.

Finite reference search uses a separate default of 2,000,000 operation
bindings. `witness`, `witness-step` and `dead-code` accept
`--max-arguments N` to change it. Finite `witness --checker rprob` also accepts
this option. Each binding is charged before its
arguments are constructed, including calls rejected after binding and
calls without parameters. For a parameterized operation, the leading
checks that do not read arguments are evaluated once for each state. If
one is false, the operation spends no argument trials in that state.
Exhausting this budget reports
`{"kind":"budget","resource":"arguments"}`. A witness found within the
budget remains available with `complete: false`.

For SAT, the declaration counts are checked against ralloy's limits
before parsing or solving the generated Alloy. For example, a model with
nine fields lists SAT in `unsupported` with the eight-field limit.
Other eligible checkers can still report their results. A named check
with an ineligible checker returns the reason as a command error.

IR files from adapters must describe a complete model to be checked by this
CLI. If an adapter lists missing source parts in `omitted`, idealis-check reports
them and exits before running any checker.

A run whose question no checker decided exits with 3 and says why:

```text
Late: no definitive reachable result: the budget of states ran out; a larger --max-states may answer it
```

### Raise a limit on the size of a model

Some sizes are refused before a search, so that a mistake in a model does not
take all the memory: how long a sequence is, how many elements a `fold`
visits, how many values of a type a checker lists. The refusal ends with the
argument that allows the model:

```text
line.ideal:3:32: Syntax: size 40 outside 1..=32; --limit sequence=40 allows it
```

Every command that reads a model takes `--limit NAME=NUMBER`, several times
or as `--limit sequence=40,fold=40`. `idealis-check limits` lists the names
with their values and the largest value each may take. Choose a number for
the time and the memory at hand: a larger one changes no definite answer, but
the search it allows may take longer or need more.

Where counting stopped at the limit, the refusal does not know the size that
the model needs, and suggests four times the limit. A limit that the
representation of a state fixes, such as the 64 bits of a word, is not in the
list, and neither are the bounds on nesting that keep the stack safe.

A Rust program sets the same limits with
`idealis_check::project::set_limits` before it loads a model. The model
carries them, so the checkers it is given to use them too.

## Witnesses for replay

```sh
idealis-check witness examples/model-patterns/outbox/delivery.ideal StoppedAfterSend
```

A reachable state or violation includes a `trace` with `config`, `initial`,
`commands`, and `finalState` in the same JSON shape used by the runtime adapter.
A violated transition includes the offending operation. The validator will
reject an operation that violates the model when replaying that final step.
A trace can be empty for an initial-state witness.

`--states` adds two lists to the trace (#314). `states[i]` is the state after
`commands[i]`, and `changes[i]` holds only the variables whose value
`commands[i]` changed, an empty object for a stuttering `null` edge. The
commands are replayed from `initial` with the reference evaluator, without
checking properties, so the last state is `finalState` even when it leaves the
integer scope or breaks a declaration. A range sort's values, arguments and
relation keys are integers, held to the range. A replay that does not end in
`finalState`, or a trace without commands whose `initial` is not its
`finalState`, is an error. `witness --checker rprob`, `witness-step` and
`observation-pair` (each trace of the pair) take the same option.

```sh
idealis-check witness examples/model-patterns/outbox/delivery.ideal StoppedAfterSend --states
```

The reference evaluator stores paths only for this subcommand. It returns a
shortest witness when `complete` is true. The finite witness search narrows
configuration and initial-state candidates using unconditional equalities
and empty-set constraints. With `--max-states N`, an incomplete search can
return a witness it has already found, or `unknown` with a null trace.

Use `idealis-check witness MODEL QUESTION --checker rprob` to record a path from
the rprob bitset search. The option covers its supported state, transition,
declaration, scope and temporal questions. The trace uses the same replay format.
`--max-states` sets the state budget. Finite rprob witnesses can also set
`--max-arguments`. Models with indexed action arguments use the default
argument budget when the limit is omitted. The temporal graph uses the default
rmodel operation-instance budget.

For `idealis-check witness MODEL Scope --checker rprob`, the reference runtime
executes the path found by rprob once to recover all writes of the final
operation in `trace.finalState`, including values outside the scope. A scope
exit sets `complete` to false. Exploration continues through states inside scope.

### Find a step satisfying a predicate

```sh
idealis-check witness-step examples/model-patterns/subscriptions/partition-restart.ideal receive \
  'attempt = Second and before(active) = Third and some before(Third.requested) and unchanged(accepted)'
```

The predicate can refer to the selected action's arguments and the model's
`derive` declarations and use `before`, `after`, and `unchanged`.
Use `no none` to find any invocation.
The reference evaluator searches
transitions whose guard holds and whose next state fits its declarations
and scope. A `reachable` trace includes the matching action as its last
command. A complete search with no match returns `unreachable`. No initial
state returns `empty`. An exhausted budget or a scope exit can leave a
query `unknown`. A trace is guaranteed to be shortest when `complete`
is true. Replay with `validate` also checks the model's declared transition
properties.

For a violated temporal question, either explicit search or rprob can supply a lasso.

```sh
idealis-check witness examples/model-patterns/worker-fairness/competitive.ideal InstanceWeak
idealis-check witness examples/model-patterns/worker-fairness/competitive.ideal InstanceWeak --checker rprob
```

A regular `--checker rprob --question InstanceWeak` check returns the same replay
data as `answers[].lasso`.

The witness adds a zero-based `trace.loopStart` to the same JSON shape.
Run the commands before `loopStart` once, then repeat the remaining commands.
The last edge returns to the loop entry, which is also `finalState`.

idealis-check replays rprob's proposed lasso against the reference evaluator, including
its fairness and temporal conditions. An incomplete graph, scope exit or
declaration violation yields `unknown` for a temporal question.
A `null` command represents a stuttering edge with no runtime operation.

For witness generation, each in-scope combination of action arguments has its
own transition label. The export uses that label to return the chosen
arguments and checks the edge against the reference evaluator. The compiler
allows up to 4,093 concrete action instances in this lowering. The regular
checker still explores the quantified transitions. A finite replay exercises
a chosen number of iterations.

## Finding a pair of indistinguishable snapshots

`observation-pair` selects reachable states satisfying a named `reachable`
condition. Supply state-variable names in `observe` and `distinguish`.
Within each configuration, it finds two states with the same observed
values and different internal values. Each returned trace contains
`config`, `initial`, `commands`, and `finalState`, like a finite witness.

```sh
idealis-check observation-pair examples/model-patterns/object-store/multipart-reconcile.ideal - <<'JSON'
{"at":"LatestObservation","observe":["observed","result","proof"],"distinguish":["versions"]}
JSON
```

A completed search returns a shortest pair by total command count, or
`unreachable` when no pair exists. An empty initial space returns `empty`.
If enumeration is incomplete and there is no pair, the verdict is
`unknown`. A pair found before exhaustion remains valid with
`complete: false`, with no shortest-path guarantee. The comparison uses
the selected final snapshots and can pair histories of different lengths.

Set `"comparison":"history"` to compare the initial observations and the
observations after each public operation. By default every operation
produces an observation, including an explicit no-op. Command names and
arguments can differ between the matching public steps.

Supply `"silent":["retry"]` to let either side take those operations
without sampling an observation. Internal operations still count toward
the shortest total command count and appear in the returned traces.
Their state changes can affect later observations. Both final states
must satisfy `at`. The budget includes configurations, initial candidates
and pairs, action bindings, silent moves, and public successor pairs. For a transient notification example, use `notice-history.ideal`
with `StrictDone` or `OptionalDone`.

For a conditionally public operation, use an `emit` rule:

```json
{
  "at": "Finished",
  "comparison": "history",
  "observe": ["phase", "publicExhaustion"],
  "distinguish": ["attempts"],
  "emit": [{
    "action": "retry",
    "event": "exhausted",
    "when": "some after(exhaustion) and no before(exhaustion)"
  }]
}
```

Try it with `examples/model-patterns/subscriptions/retry-threshold.ideal`.
The optional `when` is a transition expression with the operation's
arguments in scope. If it is omitted, the rule always emits. If it is
false, the operation takes a silent step. A named event matches the same
name and the same `observe` fields from the resulting state. An operation
may have one rule and cannot also appear in `silent`. The query applies
these rules during reference exploration.

Both `observe` and `distinguish` accept state fields and model-level
`derive` names in snapshot and history comparisons. A derived field in
an emitted event is a sorted array of tuples. For example, a unary value
is `[["Done"]]`, a binary pair is `[["Pending","Exhausted"]]`, and
an empty result is `[]`. State fields keep their generated binding format.
`idealis-check generate <model> ir` saves the checked expressions in the optional
`derivations` field, so these queries work with the generated JSON too.

Each history trace has an `events` array. Entries have a one-based
`step` into that trace's `commands`, the event name, and the projected
`observation`. The array contains named emissions from `emit` rules.
Ordinary observations for actions without a rule are still used in pair
matching. The initial observation has no event. Two traces may list the
same public events at different steps.

The TypeScript example helper `replayEvents` checks these predictions
against an adapter's cumulative `observeEvents()` after each operation,
alongside the ordinary state comparison. The operation must settle the
observations that are due at that step before returning.

Snapshot sets are sorted by their JSON representation in witnesses,
`validate` responses and generated states. Sequences keep their element
order in the `$sequence` field. Validation accepts set elements in any
order.

A model may name an action argument `kind`. In command JSON and the
generated TypeScript `Command` type, that argument uses `"$kind"`.
For example, `choose(kind: Choice)` with argument `Second` becomes
`{"kind":"choose","$kind":"Second"}`. Schema, witness export, validation,
and the generated decoders use the same key.

## Dead behavior

```sh
idealis-check dead-code model.model
idealis-check dead-code model.model --max-states 200000
idealis-check dead-code examples/model-patterns/checkout/checkout.ideal --instances capture
```

The reference evaluator checks whether each action's guard holds for some
argument binding in a reachable state. JSON reports `coverage` and a status
for each action. A witness makes it `reachable`. A complete, nonempty
search with no witness makes it `unreachable`. A search that runs out of
budget or leaves the integer scope reports unseen actions as `unknown`.
A model without initial states reports `empty`. The budget counts
configuration candidates, initial candidates, and reached states.
Reference searches take fixed values from unconditional facts and initial
constraints, then check the full constraints on the remaining candidates.
`Declarations` checks multiplicity violations in updates separately.

`--instances ACTION` adds the selected action's argument bindings to
`instances`. Each entry has an `action`, an `args` object with values
in the bindings' JSON format, and a `status`. In the checkout example,
`capture` is reachable and its amount-zero binding is unreachable.
The option accepts at most 4,096 bindings for the selected action
(`--limit instances`). Bindings
cover the declared finite domains, including inputs the guards intentionally
reject.

Exit status is 0 for complete coverage with no unreachable action or selected
instance, 1 if one is unreachable, 2 for invalid or unsupported input
(including IR with adapter omissions), and 3 for unknown or empty coverage.

## Audit reachability across a model

```sh
idealis-check coverage examples/model-patterns/crash-recovery/receipt-wire.ideal --max-states 20000
idealis-check coverage examples/model-patterns/subscriptions/partition-snapshot.ideal --instances
```

The report uses one reference search to evaluate every operation and the
conditional updates recorded from source. Each operation has a `status` and a `branches`
array with the same source locations and replayable traces as `idealis-check branches`.
For example, `deliver` is reachable in the receipt model, but the arm that
records conflicting decoded results is unreachable.

`coverage` describes operation exploration and `branchCoverage` describes
update groups. An IR without a branch map reports operation reachability and
sets `branchCoverage` to `unsupported`, with `branches: null`. For branch
diagnostics, use the source, the project manifest, or the IR with a branch
map. The report includes conditionals anywhere in assignment values, including
record fields and local bindings expanded into those values. The
`embedded_value_conditionals` exclusion still covers predicate evaluation,
such as a conditional inside an `if` condition or a `select` filter.

Pass `--instances` to include each operation's argument bindings in the same
search. The output adds `instances` to each operation and `instanceCoverage`
to the report. In the partition snapshot model `read` is reachable and
reading `Orders` at `Three` is unreachable. The catalogue has a total limit of
4,096 bindings (`--limit instances`), assigned in model order. An operation whose catalogue cannot
be included reports `instances: null` and an `instanceDiagnostic`. The
remaining catalogues are still checked and `instanceCoverage` is `partial`.

Exit 0 (`clear`) means a nonempty complete search reached every operation
and every requested argument binding and update arm without an unreachable expectation, and confirmed
every such expectation. Exit 1 identifies a definite unexpected absence
(`unreachable`) or a reached arm marked `expect unreachable`
(`expectation_mismatch`). Exit 3
(`inconclusive`) reports an empty or incomplete search, or an unsupported
branch check or a partial instance catalogue without a definite unreachable item. Exit 2 reports invalid
input. Where available, reached arms retain their witnesses after a budget is
exhausted. A scope exit or broken declaration leaves unobserved arms unknown.

## Find paths through conditional updates

```sh
idealis-check branches examples/model-patterns/subscriptions/partition-snapshot.ideal publish
```

Each source-level `if { … } then { … }` update group has a file, line,
and column under `source`, plus `then` and `else` results. A reachable arm
has a replayable trace ending with the selected operation. The search
uses the original conditions and the enclosing arms of each nested group.
Omitting `else` still yields a result for taking the implicit arm.

The report covers conditional update groups and conditionals in assignment
values in model source and linked projects. A value branch is marked
`"kind": "value"`. For a conditional written in a local update binding,
`binding` identifies the local name. An arm is reached when an enabled
update evaluates any of the binding's reported assignment uses. A binding
used only in predicates or with no assignment uses contributes no rows.
For example, run `idealis-check branches` on the `close` operation
in `examples/model-patterns/stream-terminal/split-terminal.ideal` to
inspect the three terminal boundaries. JSON IR contains flattened
assignments. The branch map supplies source locations and nesting.

With `complete: true`, each found trace is shortest and an absent arm is
`unreachable`, or `empty` when the model has no initial state. With incomplete
exploration, absent arms are `unknown`; any already found trace is kept.
Use `--max-states` and `--max-arguments` to set search budgets. The command
prints the JSON report; inspect the per-arm verdicts to gate coverage.

To document an arm that is deliberately unreachable, put
`expect unreachable "reason"` between `then` or `else` and the update
block. For example:

```text
if { accepted != decision }
  then expect unreachable "Compatible encodings decode to the same decision" {
    conflicts = conflicts + attempt
  }
```

The annotation makes a coverage expectation. The search still explores
the arm if its condition becomes true. An annotated arm reports its actual
`verdict`, the `reason`, and whether the `expectation` is `matched`,
`mismatch`, or `unknown`. Incomplete exploration or an empty initial
space leaves an unobserved expectation `unknown`. An explicit empty
block `{}` can be used to annotate the else arm that preserves state.

For a direct conditional assignment, put the same annotation before the
selected value.

```text
closed = if { fenceOffer in closedAt } then true
         else expect unreachable "The required checkpoint is the closed revision" false
```

The expectation is recorded in the branch map alongside the source
position. Conditionals nested under another expression or in a local
binding cannot carry these expectations.

### Carry branch diagnostics alongside the IR

```sh
model=examples/model-patterns/subscriptions/partition-snapshot.ideal
idealis-check generate "$model" ir > model.json
idealis-check generate "$model" branch-map > branches.json
idealis-check coverage model.json --branch-map branches.json
idealis-check branches model.json publish --branch-map branches.json
```

Generate both files from the same source revision. The branch map has its
own format version and binds its positions and selectors to the canonical
typed IR. A different IR or corrupted map produces exit 2. During replay,
the locations identify the original fragment even when the source files
are absent. Version 5 stores paths for update groups whose rows are part of
one assignment with other rows (#416). Version 4 stores paths for inline
conditionals inside assignment operands. Version 3 stores paths for conditionals from expanded local
bindings, version 2 records direct conditional assignments, and version 1
describes update groups only. Earlier maps remain readable. Generation
uses the earliest of versions 2 through 5 that records all the paths.

## Find a state with no enabled operation

```sh
idealis-check deadlock examples/model-patterns/worker-locks/reversed.project.ideal --unless BothFinished
idealis-check deadlock examples/model-patterns/worker-locks/ordered.project.ideal --unless BothFinished
idealis-check deadlock examples/model-patterns/worker-barrier/reuse.ideal --unless EveryonePassed --ignore-stutter
```

`deadlock` searches reachable states for one where every operation's guards
reject every argument binding. `--unless NAME` excludes states satisfying
the formula of a named `reachable` declaration such as `BothFinished`.
An enabled operation counts even if it leaves the state unchanged.

With `--ignore-stutter`, enabled operations whose valid successor equals the
current state are omitted when deciding whether the state has an exit.
For the barrier this lets a wait probe run without masking a stalled round.
The query tests each state's immediate successors. Cycles between distinct
states require a temporal check.

The JSON includes a replayable trace when a deadlock is found. With complete
coverage, the trace is shortest across the configurations. The reversed lock
order reaches a circular wait after two acquisitions. With a shared lock
order, the only state without an enabled operation is orderly completion.

Exit status is 0 when the complete search rules out a deadlock, 1 when it
finds a deadlock, 2 for invalid input, and 3 for empty or inconclusive
exploration. State or argument budget limits, integer scope exits, and
multiplicity violations carry diagnostics. An update that would violate its
declaration still has an enabled guard. If the search finds a deadlock
elsewhere, it still returns that witness with `complete: false`.
This also applies with `--ignore-stutter`: a scope exit or malformed
successor prevents a stall verdict at its source state.

A model can declare the same question as a property, which every config
checks like an invariant:

```ideal
deadlock TraceStuck unless { ti = 2 }
```

Its `violated` is the command's `reachable`, and its `holds` is
`unreachable`. The reference, explicit and rprob checkers answer it; SAT
reports it unsupported. `witness MODEL TraceStuck` returns the path. For a
model with configs, pass `--config NAME` to `deadlock` or `witness`.
`--ignore-stutter` exists only on the command.

A deadlock is a state with no operation left. To find a state where operations
remain but none of them leads to completion, declare
`always reachable NAME { condition }`: it holds when every reachable state has
a path to the condition. The reference, explicit and rprob checkers answer it;
SAT reports it unsupported. `witness MODEL NAME` returns the shortest path to
a state without one. `always reachable NAME { condition } unless { other }`
leaves out the states where `other` holds, such as those after a defeat: they
need no path, though a path may pass them.
`always reachable NAME(d: Door) { condition }` asks for each door on its own:
`args` in the answer and in the `witness` output names the first value that the
nearest such state has no path for. `lacking` in the answer lists every such
value, nearest state first, with the `depth` of that state and the number of
`states`:

```json
"lacking": [
  { "args": { "d": "Outer" }, "depth": 2, "states": 3 },
  { "args": { "d": "Inner" }, "depth": 2, "states": 3 }
]
```

The list stops at 1,000 values; `detail` counts them all. To get the path for a
value other than the first, pass its `args` to `witness`:

```sh
idealis-check witness fixtures/always-reachable/airlock.ideal Opens --config bothJam --args '{"d":"Inner"}'
```

Its `verdict` is about that value alone, so it is `holds` for a value with a
path from every reachable state. `--checker rprob` works with and without
`--args`.

rprob goes furthest on large models. The reference checker stops at 2,000,000
pairs of a state and a value, and the explicit one refuses more than 4,096
values. rprob takes up to 2,000,000 values, and settles most of them without
reading the condition in every state; it stops after 300,000,000 reads and
steps between states. With a value found by then, a checker that stops answers
`violated`, adds the `arguments` budget to `diagnostics` and writes
`at least N of the M values` in `detail`: other values may lack a path too, and
from a nearer state. Without one it answers `unknown`.

## Check whether a data type has values

```sh
idealis-check refinements examples/model-patterns/payment-data/payment-refined.ideal --type Request
```

`domain` solves the type's `where` clauses with rusmt over mathematical
integers and nonnegative naturals. `scope` answers the same question with
the model's integer interval applied to the value's fields. For example,
`data Amount = Nat where { value >= 10 }` with `scope Int = 0..2`
returns `domain: sat` with a value and `scope: unsat`. A refinement
requiring a negative `Nat` returns `domain: unsat`.

The value has the same JSON shape as the generated decoders expect, so
it can seed a test. This command checks type domains without evaluating
`init`, guards, or transitions. Specify `--type NAME` to select one
data type. By default it checks declarations that have a `where` clause.
Source files and projects retain declaration locations. JSON IR inputs
include the type name.

The exit code is 1 if any selected type is empty, 3 if a check is
undetermined or no refinement is selected, and 0 if each selected type
has a value and all scoped queries completed. A scope without values
does not change that exit code. `--max-work N` sets the rusmt work
budget independently for each query.

## Lean snapshot oracle

```sh
idealis-check lean-oracle fixtures/rcheck/bank.ideal formal/rmodel/Bank.lean
```

The reference evaluator must finish a nonempty search within the model
scope and the `--max-states` budget. idealis-check runs the linked Lean file with
`lean --run`, passing a JSON array of `{ "config": ..., "state": ... }`
observations on stdin. The values use the same encoding as the generated
Rust and TypeScript bindings. The file's `main` returns a JSON array with
one boolean per observation in input order. [The bank oracle](../../formal/rmodel/Bank.lean)
defines an independent Lean `Prop` for balances and evaluates it with `decide`.

A false result returns its configuration and state and exits 1. Empty
or incomplete exploration exits 3 before invoking Lean. A model declaration
violation, Lean failure, or invalid response exits 2. A successful result
covers the finite set of observations. Lean theorems have the scope of their
own statements. Run `just idealis-check-lean-oracle` with Lean on PATH to exercise
the normal bank, the weakened model, and invalid oracle responses.

## Implementations

`idealis-check generate <model> rust|typescript|schema|states` writes bindings for
an implementation: a Rust trait with one method per action, TypeScript types
with a JSON Lines driver, and JSON Schema of the configuration, the state and
the commands. `idealis_check::conform` replays the implementation along the
reference semantics and reports the shortest command sequence where it
differs.

`idealis-check generate <model> typescript-types` emits TypeScript declarations
for the model's values, configuration, state and commands. Save the output as
a `.d.ts` file and consume it with `import type` in the adapter. Validation of
runtime values is available through `validate` and replay. For projects with
an export list, `--public` limits the generated command union to that list.

The [runtime model patterns](../../examples/model-patterns/README.md) show how to connect a browser, a Node.js callback batch, or an object store to model predictions through an asynchronous observation adapter.

### Conform a timed state machine

A sans-IO machine that waits minutes or hours is modeled in small time units
that keep only the order its properties read. [wait.ideal](../../fixtures/composition/timed-wait/wait.ideal)
saturates its elapsed time at `cap` and has a config for each change of that
order; the [cheat sheet](../idealis-model/CHEATSHEET.md#時間を待つ状態機械)
lists the patterns. The driver owns the clock: it maps one model unit to a
fixed number of milliseconds, passes the time to the implementation with
each command, and advances the clock only when the command is accepted.

A value the implementation computes from the last time it received, such as
the time waited or "poll again 500 ms after the last tick", is current only
right after the call that set it. If the driver advances its clock without
calling the implementation, the value is stale until the next call, and
comparing it then reports a mismatch that comes from the driver's mapping,
not from the implementation. Read such a value right after the call, or
compute it from the driver's clock.

To compare a component alone, follow `export model Wait { … }` with a root
`model WaitAlone { … }` in the same file and run `conform` on `WaitAlone`.
The root declares no state of its own, so the state compared is the
instance's (`w_phase`, `w_elapsed`, `w_retried`); config relations are not
state. Taking the component's inputs as behavior arguments (`tick(r: Reading)`)
instead of reading the environment through ports makes the commands match the
implementation's entry points. The composition
[watch.ideal](../../fixtures/composition/timed-wait/watch.ideal) builds the
argument from another component with `includes w.tick(env.reading(true))`.
[The tests](tests/timed_wait.rs) run `conform` on `WaitAlone` against an
implementation that keeps its waits in milliseconds: it matches in both
configs, and the same implementation giving up one unit late is a mismatch.

### Conform what a behavior returns

A behavior can return a value to its caller (#395): `-> name: T` after the
parameters and `return value` at the end of the body.

```ideal
behavior offer(item: Item) -> bought: Bool {
  guard { item not in owned }
  update { if { gold >= 2 } then { gold = gold - 2, owned = owned + item } }
  return gold >= 2
}
```

`conform` and `conform_observed` compare the value of each accepted command
with the model's, and report `a different result bought` with both. The
result is no part of the state, so it adds no states. A `transition Paid on
offer { bought iff item in after(owned) }` reads it by name (#400); no other
property does. A generated Rust method returns `Option<bool>` instead of `bool`, with
`None` for a refused command; the other targets return the value in their
own form. A driver written by hand implements `Driver::answer`, which
returns a `Reply` with `accepted`, `state` and `result`. A JSON Lines driver
adds `result` to its reply:

```json
{ "accepted": true, "result": false, "state": { "gold": 1, "owned": ["Bow"] } }
```

`Results` in the JSON Schema gives the type of each behavior's result. A
driver that answers without a result where the model has one makes the report
an `error`; a result the model does not have is ignored. `refines` compares
the results of two models
([below](#check-that-a-detailed-model-refines-an-abstract-one)); `validate`
and the `pbt-*` targets do not compare results.
[The tests](tests/results.rs) check an implementation that differs only in
what it returns.

### Conform what the implementation shows

`conform` compares the whole state, so the driver has to report every
variable of the model. When the implementation keeps part of it private,
such as a deadline or a count of samples, use
`conform_observed(&model, &mut driver, budget, &observe)` instead (#310).
`observe` names state variables and model-level `derive`s without
arguments, as `observation-pair` does, and the driver reports an object with
exactly these fields. A `derive` says how the model's state maps to what the
implementation shows:

```ideal
enum Shown = Open | Closed
var phase: one Phase      // Waiting, Seen or GaveUp; private
var elapsed: one Nat      // private
derive shown = if { phase = GaveUp } then Closed else Open
```

```rust
let report = conform_observed(&model, &mut driver, Default::default(), &["shown".into()]);
```

A variable has its form from the JSON Schema of the state and is validated
against it. A `derive` is a set, its unary tuples as elements
(`{"shown": ["Open"]}`); a scalar stands for a set of one value and `null`
for the empty set, so the driver can report `{"shown": "Open"}`. Any other
field, or a missing one, makes the report `invalid`. An unknown or repeated
name is an `error` before the driver is called.

Several model states can show the same observation. The search keeps every
state the observations so far allow, and a step matches when one of them
leads to what the implementation shows; a mismatch lists each different
expectation under `anyOf`. A refused command fits a state that does not
enable it, and the search does not narrow on a refusal. Each set of model
states is visited once, through one path: if the implementation's hidden
state differs between two paths to the same set, only one of them is tried.
[The tests](tests/conform_observed.rs) check a wait that hides its elapsed
time.

### Check that a detailed model refines an abstract one

`refines` checks a detailed model against an abstract model, not against an
implementation (#323). The detailed model refines the abstract one when,
seen through the abstract model's variables, every reachable initial state
is an abstract initial state, and every reachable step is either an abstract
step or leaves those variables unchanged (a stutter).

The mapping is written in the detailed model. For each variable of the
abstract model, the detailed model has a variable or a `derive` without
arguments of the same name, the observation of `conform_observed`. The two
models declare the shared sorts, and atoms are matched by name:

```ideal
// abstract: var phase: one Phase, with start, finish and reset
enum Stage = Fresh | Queued | Busy | Over
var stage: one Stage
derive phase = if { stage in Fresh + Queued } then Idle
  else if { stage = Busy } then Running
  else Done
```

```sh
idealis-check refines queue.ideal job.ideal
idealis-check refines queue.ideal job.ideal --config small --abstract-config small
```

The report has `status` (`refined`, `violated`, `empty`, `unknown`, `error`)
and, under `actions`, the abstract actions that each detailed action matched,
with `(stutter)` for steps that change no abstract variable. A `violated`
report gives the detailed configuration, the detailed commands to the failing
step, and the abstract variables `before` and `after` it. `before` is absent
for an initial state. The exit status is 0 for `refined`, 1 for `violated`
and 2 otherwise.

An abstract behavior with a result (#401) answers its caller, so the detailed
behavior of the same name has to give the same answer. Each step of it is a
step of that abstract behavior, with the same arguments, result and abstract
variables. That includes a step that changes no abstract variable, such as a
refused offer or a question:

```ideal
// abstract
behavior owns(item: Item) -> yes: Bool { return item in owned }
// detailed: `a different result yes`
behavior owns(item: Item) -> yes: Bool { return item not in owned }
```

- Arguments are matched by name. One that only one of the two behaviors has
  may take any value, and then one equal answer among several is enough.
- The values are compared, not the declared types or the results' names.
- The report of a different result has `expected` and `actual`.
- A detailed behavior of that name without a result makes the report an
  `error`, with alternatives (`when { … } includes …`) or without (#405).
  `actions` and `path` name the alternatives themselves. A result that only the detailed behavior has is ignored.
- A detailed behavior of another name cannot take a step that only an
  answering abstract behavior takes. Wrap it in one of the abstract name:
  `behavior buy(item: Item) includes purchase(item) -> bought: Bool { return purchase.ok }`
  returns what `purchase` returns as `ok` (#404).
- In a `refined` report, `uncompared` lists the abstract behaviors with a result that no detailed
  step was compared with. The detailed model may lack them, misspell them or
  never enable them.

`--config` selects the detailed model's config. The abstract configuration
is the one whose configuration relations have the detailed configuration's
values. Without `--abstract-config`, every configuration of the abstract
model is a candidate. If none matches, the result is `error`.
`--max-states` (default 1,000,000) bounds the detailed and abstract states
together, and running out gives `unknown`, not `refined`.

Only safety is checked: the detailed model does nothing the abstract one
forbids. Whether it also does what the abstract model's fairness promises is
not checked, and neither are the abstract model's properties. Those still
need their own run. A composed model can be checked against a flat
description of its outputs. [The tests](tests/refines.rs) check the
composition of two counters this way.

### Check that invariants are inductive over unbounded integers

`inductive` asks whether each invariant is inductive (#323): kept by the
initial states, and by every step from a state that keeps it and the other
invariants expected to hold. Atoms of finite sorts are expanded within the
scope, but integers are unbounded, so an `inductive` answer holds for every
integer value, beyond `scope Int`. A model with configs is checked with its
rels left free unless `--config` names one, so a bound such as `count <=
limit` is shown for every `limit` at once. Each config scope that differs is
checked in turn, and an invariant keeps its weakest answer, since a config
with more atoms can break what holds with fewer.

```sh
idealis-check inductive handshake.ideal --config alternating
idealis-check inductive limit.ideal --max-work 1000000
```

Each invariant gets one answer:

- `inductive`: every condition of the model is unsatisfiable.
- `strengthened`, with `lemmas`: inductive together with the listed lemmas
  and the other invariants shown with them (plan 0178). When some invariant
  has a CTI or its conditions run out of work, Houdini's method searches lemmas of one or two letters: a
  membership of a variable relation, such as `Old in stored`, or a
  relation or key being nonempty, such as `some favored`, and, while at most
  64 letters, an integer variable equal to an integer of `scope Int`, such as
  `releaseCount = 0`, or a key's image equal to a variable, such as
  `First.pending = generation`. Each candidate or invariant that an initial state or a step
  breaks is dropped until none is. Memberships of atoms are tried first,
  and memberships of records and sequences of atoms only for the
  invariants left. For an invariant still left, its CTIs are blocked as in
  IC3: the letters of a CTI's state, less each letter whose absence keeps
  the state unreachable from outside, give a clause of any length, such as
  `(Original in sent and Original in taken) implies Original in promised`,
  and a state that enters it is blocked first (at most 64 states for one
  invariant). The lemmas left are reduced and written in the model's
  syntax, such as `Old in replyPending implies Old in stored`; they hold in
  every reachable state. An empty `lemmas` means the invariant needs no
  lemma, only to leave out an invariant that is not shown. With more than
  64 letters, up to 8192, only single letters are candidates, in at most 4
  rounds, with no comparisons and no blocking; the absent memberships are
  first dropped at once if the rest still shows the invariants.
- `relative`: this invariant's conditions are, but some other invariant it
  assumes is not shown inductive.
- `not-inductive`, with a `cti` (`config`, `state`, and `command`, none for an
  initial state): a counterexample to induction. Its state keeps the
  invariants but need not be reachable, so an invariant that holds within the
  scope can still be not inductive and need strengthening. The CTI is
  confirmed by the reference semantics before it is reported. A `choose`
  from an empty set is an evaluation error there (#320), so a state or step
  where an invariant, the initial condition or a step would choose from an
  empty set is a CTI too, with the error as its `reason`. As in the
  reference evaluator, the parts of `and` are evaluated in order while
  they hold, the right side of `or` only when the left fails and of
  `implies` only when the left holds, so a `choose` behind a false premise
  is no error. A quantifier's body counts as evaluated for every element,
  which may leave an `error` where the reference evaluator stops early.
  Lemmas are not sought for such a model.
- `budget`: rusmt ran out of `--max-work` (default 200,000,000 per condition).
  rusmt solves each condition with clause learning (`solve_cdcl`), so
  `budget` follows the size of the problem rather than the number of
  Boolean case splits.
- `rejected`: rusmt does not solve a condition, such as a product of two
  variables. Sums such as `x + y <= 10` are linear integer arithmetic, which
  rusmt decides by simplex and branch and bound (plan 0177).
- `unsupported`: the invariant is outside the fragment, with the `reason`.
  The other invariants are checked without assuming it. Relations from
  integers, sets of records with integer fields, and types with more
  than 4096 values per slot are not encoded. Records and data are tuples
  of their fields, and their refinements hold in every state; a variant
  value is its tag and payload, and a sequence its elements up to `max`;
  a sequence with more than 4096 values has one value per length, each
  element an index into the values of its element sort, and `#` of its
  elements compares them pairwise. A `closure` whose ranked encoding
  would have more than 100,000 terms is a relation of its own that holds
  the edges and only pairs from a node with an edge out to a node with an
  edge in: a condition is then satisfiable for every relation between
  those bounds, the closure among them, so an unsatisfiable one is still a
  proof. Such an invariant is not assumed for the others, and a step that
  assigns no rel an invariant reads is checked only for its faults.
  A quantifier over `Int` or `Nat` without a range runs over the values of
  `scope Int`, as in the reference evaluator (plan 0177). Counts of atoms, `closure`, `reachableFrom`
  and `withoutKeys` are (plan 0176), as are memberships in ranges
  (`lo..hi`), `choose`, and sets of integers
  (plan 0177). A relation keyed by records (#385) has a row per key value,
  every combination of its fields within `scope Int`, as in the reference
  evaluator; a range sort whose ends a config fixes is its integers, so
  without `--config` each config is checked with its own ends and each
  invariant keeps its weakest answer. A quantifier, `select`, `sum` and
  `map` over a record sort run over its values or the rows of their
  bounding set. A `fold` runs over each value of its sequence, or a range
  whose ends a fact or config fixes, in order (#386); the accumulator is
  carried as terms of the ones before while it has at most 16 values, and
  named past that. A product with a factor that a fact or config fixes
  is linear. A product of two other terms, such as `size * size` without
  `--config`, is an auxiliary integer equal to `k * b` where the first
  factor is `k`, for each `k` from -16 to 16, and beyond that only of the
  sign the factors' signs give; the true product is among its values, and
  a CTI with integers within 16 has it exactly. `/` and `%` by a divisor that a fact or config fixes are an
  auxiliary quotient bounded by it (#384); by a const that only the configs
  fix, without `--config`, the divisor is any positive integer, as every
  config must make it, and the quotient and remainder are integers bound
  only by what holds for every positive divisor (between 0 and the value,
  0 below the divisor, at least 1 from it). That admits the true values
  among others, so `inductive` stays sound and a CTI that needs the exact
  value is not confirmed.
- `error`: a CTI the reference semantics does not confirm.

The exit status is 0 when every invariant is `inductive`, 1 for a confirmed
CTI, and 2 otherwise, also for a model without invariants.

A set of integers has one Boolean per integer of `scope Int`, so its
elements stay within the scope, and a step that would store one outside it
is not taken; so does a relation keyed by records with an integer field.
The report lists such relations under `bounded`: for them an
answer covers the scope only, while the other integers stay unbounded. The prototype and
its corpus run are in plan 0170.

## Split sources and boundary properties

A model can be split over several `.ideal` files. A composition file
reads them with `import "./file.ideal"`, in order, and the files are
parsed together with one model name and one namespace. Paths are
relative to the importing file. See the
[withdrawal](../../fixtures/rcheck/linked/withdrawal/project.ideal) and
[Raft election](../../fixtures/rcheck/linked/raft/project.ideal)
compositions. The withdrawal uses a record for money and an enum for
outcomes. A request can be accepted and later complete with
`InsufficientFunds`.

JSON projects (`.project.json`, `.rmodel.json`) and component
descriptors (`.component.json`) were an older form of the same
composition. They are errors now; write the project in `.ideal`.

A component is an `export model NAME { … }` with `port read|write NAME:
SHAPE` declarations. A composition imports it by name, instantiates it
under a namespace, and connects each port to a state variable:

```ideal
import "./request-types.ideal"
import { Storage } from "./storage.component.ideal"

instance east = Storage
instance west = Storage
connect east.receipt <- eastReceipt
connect west.receipt <- westReceipt
```

A component's own declarations become `east_head` and so on, and a
connected port resolves to the composition's state variable
`eastReceipt`. Each shared variable can have one write port, and a
write port also permits reads. Actions can assign their instance's own
variables and shared variables granted through write ports. Composition
actions can assign unclaimed variables. Namespaces prefix declarations
and generated commands. Composition formulas can refer to the flattened
names.

idealis-check checks state reads in each component against its local
variables and connected ports. This includes reads through derived
expressions, guards, updates, and properties. Components may use the
composition's types and static relations. It checks that each port is
connected, and that its shape and multiplicity match the connected
variable exactly. Generated IR contains the linked model.

`idealis-check outline MODEL` prints the files a composition reads, its
`specification` and `dictionary`, and each instance with its file and
connected ports, without linking them.

Mark an operation `export behavior` to select it for public bindings.
In a component, the linked name joins the namespace: the two-stores
composition exports `east_commit` and `west_commit`.

```sh
idealis-check generate examples/model-patterns/offline-merge/two-stores/model.project.ideal go --public
```

`--public` generates Rust, TypeScript, Go, MoonBit, or JSON Schema with
only the exported operations in command types, decoders, and interfaces.
A model without exported behaviors is an error for `--public`. `Config`
and `State` still describe the model's configuration and observation
snapshots. Rust public bindings include the trait and codecs. Use the
ordinary generation target for a driver that checks the complete model.

Checks, witnesses, validation, IR, and PBT generation use all operations,
including internal delivery. Ordinary binding generation also uses all
operations for replay.

See the [two stores example](../../examples/model-patterns/offline-merge/two-stores/README.md)
for two instances, a shared port, and a SQLite replay.

Source diagnostics report the original file and a one-based line and column.
Syntax diagnostics identify the token. Type diagnostics report the failing
operand for numeric value comparisons, or the enclosing declaration when no
operand position is available. A missing numeric value of multiplicity
`lone` includes a hint to check its presence with `some`. Model-wide checks
report the model input path.

```sh
model=fixtures/rcheck/linked/withdrawal/project.ideal
idealis-check "$model" --checker reference
idealis-check generate "$model" typescript > bindings.ts
idealis-check generate "$model" pbt-cases > cases.json
idealis-check generate "$model" pbt-typescript > boundary.ts
just idealis-check-boundaries
```

`pbt-cases` emits versioned JSON. The reference evaluator first checks that
it can completely explore the finite model. For each configuration, idealis-check
selects one witness pair per action and boundary kind:

- `integer` changes one integer argument or record field by one in the same state.
- `transition` tests the same command on both sides of one reachable state transition.
- `continuation` tests the same command after two accepted inputs that differ
  by one integer. This exposes the exact-balance boundary in the withdrawal model.

Each pair shows opposite acceptance results. Each example includes the
commands leading to the boundary and the expected snapshot after the final
command, including cases where it was rejected. Generation fails for
incomplete or invalid exploration, ambiguous initial states, or an empty
corpus. Extraction samples the earliest witness for each action and kind
within the finite scope. TypeScript generation requires the model’s integer
scope to fit JavaScript’s safe integers.

`pbt-typescript` embeds the same cases in a Node.js module with a fast-check
property. Pass `{ decodeConfig, create }` to `boundaryProperty`. The property
passes the decoded configuration to `create`. The factory returns `apply`,
which accepts the generated command JSON and returns a boolean, and
`observe`, which returns the implementation's state as JSON. The property samples and shrinks lists
of pairs, verifies that prefix commands are accepted, and compares both the
final acceptance and snapshot. The test can force every pair to be exercised
by passing `examples: [[boundaryCases.pairs]]` to fast-check. See the
[withdrawal test](../../tests/idealis-check/withdrawal.pbt.test.ts) for an adapter
using the generated bindings and a replay with a stored seed and path.

### Test data type constraints at the input boundary

```sh
model=examples/model-patterns/payment-data/payment-refined.ideal
idealis-check generate "$model" typescript > bindings.ts
idealis-check generate "$model" pbt-data-cases > data-cases.json
idealis-check generate "$model" pbt-data-typescript > data-boundary.ts
```

Call `checkDataBoundaries({ Amount: decodeAmount, Request: decodeRequest })`
from a test using the generated TypeScript bindings. Each case names a data
type, its JSON input, and whether the decoder should accept it. The generator
uses valid values from the finite model to fill the surrounding fields. It
probes below, at, and above the comparison bound. A literal bound can yield
cases outside the search scope, such as 999, 1000 and 1001 in the payment
example. It emits comparisons for which it finds both an accepted and a
rejected input.

### Check a component's behavior in a project

A component declares its contract with `assume NAME`, `guarantee NAME`
and `exercise NAME`. `assume` and `guarantee` name local `invariant` or
`transition` declarations. `exercise` names a `reachable` check so a
composition can require a concrete exercise of its inputs and behavior.
Write names without the instance's namespace.

```sh
idealis-check contracts examples/model-patterns/offline-merge/two-stores/model.project.ideal
idealis-check contracts examples/model-patterns/offline-merge/two-stores/delivery-harness.project.ideal
```

Each instance reports the verdict and source location of every declared
check. Failed safety checks and reachable exercises include a replayable
path. The search explores the project's transitions and evaluates assumptions
and guarantees as properties of that graph. A consumer's contract
passes when its assumptions and guarantees hold and all listed exercises
are reachable. This is a finite check of the supplied composition or
harness. A read-only port can be driven by the harness as project state.

Exit 0 means every declared instance contract matched. Exit 1 identifies
a violated assumption or guarantee, or an unreachable exercise. Exit 3
indicates an inconclusive result, such as no declared checks, an empty
initial space or a spent search budget. Exit 2 reports an invalid project
or ill-typed contract.

### Generated Go interface and fuzz test

Generate both files in the same Go package. For the withdrawal example the
package is `withdrawal`.

```sh
idealis-check generate "$model" go > bindings.go
idealis-check generate "$model" pbt-go > boundary_generated_test.go
```

Implement the interface in `bindings.go` and register a factory in your
test. The generated helper calls the factory with a typed `Config`.

```go
func FuzzWithdrawalBoundaries(f *testing.F) {
    CheckBoundaryCases(f, func(config Config) Withdrawal {
        return newAccount(config)
    })
}
```

`go test` replays every pair as a fuzz seed. In fuzz mode the input selects
a pair from the same corpus. Each example uses an independent instance and
checks the acceptance and snapshot of the final command. Run
`just idealis-check-go` to run the [withdrawal implementation and fault control](../../tests/idealis-check/go/withdrawal/withdrawal_test.go).

## Validate before running a command

Use a checked model to create a Rust `Validator`. Start a session with
the supplied configuration and initial state. The session checks the wire
types, finite scope, facts, initial predicates and invariants.

Only properties expected to hold constrain the observed states:
invariants and transition properties whose verdict, after the `expect` and
the selected config, is `holds`. A property expected to be `violated`
states that some run breaks it, so a state or step that breaks it is still
inside the model. `reachable` and temporal properties never constrain a
state. `Declarations` and `Scope` always do, because a state outside them
has no wire form.

The validator decodes just the supplied values according to their declared
sorts. A configuration, initial state, or command can be validated even
when its full domain exceeds a checker's enumeration limit. The
[saved queue replay](../../tests/model-patterns/restored-queue.test.ts)
exercises this with a witness and a SQLite implementation.

```rust
let validator = idealis_check::conform::Validator::new(&model)?;
let mut session = validator.start(&config, &initial_state)?;
let predicted = session.validate(&command)?;
let observed = session.dispatch(&command, |input| domain.apply(input))?;
assert_eq!(observed, predicted);
```

`validate` returns the expected next snapshot and has no domain effects.
`dispatch` calls the domain only if the guard holds and the predicted
state satisfies the model. It checks the actual acceptance and state
returned by the domain. A failure or divergent response leaves that
session unusable. The model check cannot undo effects from a domain that
has already started.

Go, TypeScript and other processes can use the pure JSON interface.
Each request supplies a configuration, an initial snapshot and an
optional prefix of accepted commands. Supply the prefix for the actual
domain instance you intend to call.

To compare a computed observation, add `"derive": ["screen"]` to the
request. The response includes `derived.before` and `derived.after` maps
for the snapshots immediately before and after `command`. Each derived
value is a sorted array of tuples, such as `[["SignIn"]]`. Supply distinct
model-level derivation names. The `state` response and `initial` input
retain the generated state schema. Omitting `derive` or passing an empty
list returns just `state`.

Omit `command` to validate and return the current snapshot after the
optional prefix. With no prefix this validates the initial snapshot alone.
If `derive` is requested, `derived` is a single map for that snapshot.

```sh
idealis-check validate fixtures/rcheck/nat-account.ideal - <<'JSON'
{
  "config": {"limit": 3},
  "initial": {"balance": {"units": 3}},
  "prefix": [{"kind": "withdraw", "amount": {"units": 2}}],
  "command": {"kind": "withdraw", "amount": {"units": 1}}
}
JSON
```

This returns `{"state":{"balance":{"units":0}}}`. For a model with configs,
add `--config NAME`: the request's `config` must then satisfy that config's
pins, and the config's expectations decide which properties constrain. Invalid inputs, disabled
commands and model violations exit 2 with a diagnostic. The Rust API
distinguishes these cases in `ValidationError`.

## Save and replay implementation observations

Write a JSON object containing `config`, `initial`, the planned
`commands` array, and the collected `observations` array. The first
observation is the implementation's initial state. The remaining
observations are full `State` snapshots in the bindings' JSON form
after each command.
For a startup-only recording, use an empty `commands` array and one
initial observation. A difference in this frame is reported at step 0.

```sh
idealis-check record-itf bank.ideal observations.json > saved.itf.json
idealis-check replay-itf /path/to/bank.ideal saved.itf.json
```

The first argument to `record-itf` labels the trace. Choose the model
explicitly when replaying, including when the recording was made on
another machine. Both commands accept `-` for input on stdin.
`replay-itf` uses the same model checks as `validate`. Its output is
`matched` with the replayed step count, or `mismatch` with the command,
step, expected snapshot and recorded snapshot at the first difference.
The exit codes are 0 for a match, 1 for a mismatch, and 2 for invalid
input, including a missing observation when the recorded prefix matches.
A prefix ending in a difference can retain the rest of the planned commands.

The finite replay profile stores `config`, `command`, and `observation` in
each frame, with signed 64-bit integers in `#bigint` and absent optional
values in an empty `#tup`. It preserves the order of `$sequence`. Adapters
can project environment-specific observations into the bindings' snapshots
before writing them. [ITF format](https://apalache-mc.org/docs/adr/015adr-trace.html)

## Structured values and progress checks

```text
sequence Journal = Entry, max = 2
variant Outcome = Pending | Paid(Amount) | Rejected(Reason)
```

Use `Journal[A, B]`, `append(log, entry)`, `tail(log)`, `len(log)` and `at(log, index)`.
`tail(log)` removes the first entry and returns an empty sequence on empty input.
Indices start at zero. An out-of-range read returns the empty set. Appending
past the declared maximum leaves the scope when the result is stored.
The wire shape `{"$sequence":["A","B"]}` preserves order and duplicates.

Construct a variant with `Paid(amount)` or `Pending()`. Test the tag with
`is(result, Paid)` and read its payload with `payload(result, Paid)`.
A different tag yields an empty set. The wire shape is
`{"tag":"Paid","value":{"units":2}}` or `{"tag":"Pending"}`.
Rust, Go, TypeScript and MoonBit generate typed values and codecs.

```text
fairness weak serve
eventually FirstService { some served }
leads_to EachRequest(c: Client) { c in waiting } { c in served }
leads_to WithoutFairness(c: Client) with {} { c in waiting } { c in served }
```

Fairness over a parameterized action ranges over the action as a whole.
`with { weak serve }` or `with {}` overrides the defaults for one question.
`eventually` requires a predicate to become true. `leads_to` requires a
response each time its trigger holds. The explicit checker answers temporal
questions, with `lasso` and `loopStart` on a temporal counterexample. Safety
and reachability use the underlying transition system.

Run `just idealis-check-structured` for model checks, `just idealis-check-adapters` for Pkl,
and `just idealis-model-structured-tlc .artifacts/structured-replay` for TLC.

## Checking adjacent states

```text
transition ShippedStays {
  is(before(status), Shipped) implies {
    is(after(status), Shipped)
    payload(before(status), Shipped) = payload(after(status), Shipped)
  }
}
```

A `transition` property checks both snapshots of each enabled model
operation with valid states. This includes explicitly enabled no-ops.
Implicit waiting is outside the operation relation. An initial state with
no enabled operations has no step to violate the property. The unqualified
expression and `before(expr)` read the previous snapshot. `after(expr)`
and the experimental postfix prime read the resulting snapshot.
The same property is checked by the runtime validator before dispatch.

Use `transition Name on deliver { ... }` to constrain a single operation.
The formula can use that operation's parameters in either snapshot. In
the retry example, the actual request ID selects the effect whose value
must stay the same on redelivery. [Retry model](../../examples/model-patterns/retry/delivery.ideal)

`just idealis-check-transition` runs the regression tests.
`just idealis-model-transition-tlc .artifacts/transition-replay` checks the
lowered models with TLC. The reference and explicit checkers support
these properties. The SAT backend also checks transitions in its Alloy
fragment up to the model’s `steps` bound. For `on`, it checks each binding
of the named operation that can produce the step, even if another binding
or operation produces the same pair of snapshots.
