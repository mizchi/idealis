# idealis-spec

Idealis specifications connect domain vocabulary and natural-language rules
to formal properties and implementation symbols. Its document adapters read native `.ideal` specifications and JSON produced from Pkl. See the [language architecture](../../docs/language-architecture.md).

- `idealis_spec::links` decides what is static: unique ids, references that
  resolve, a closed vocabulary over the referenced models (every
  declaration has a term, every check a claim), and expectations that fit
  their checks.
- `idealis_spec::render` writes the Japanese glossary and rules as Markdown.
- `idealis_spec::documents_manifest` derives the `jev-lint docs` manifest that
  compares the glossary with every crate document (terminology) and each
  rule with its models (semantic). Those answers are advisory.

```sh
just spec-check        # links, model verdicts, freshness
just spec-write        # regenerate JSON, Markdown and the manifest
just spec-drift        # jev-lint docs, appended to .jev-lint/judgments/spec
```

The specifications are `spec/idealis.pkl` (the vocabulary of idealis
itself, rendered to `docs/glossary.md`), `fixtures/rmodel/spec.pkl`, and
`spec/rmodel-design.pkl`. The first two check claims through ralloy's SAT
and rtlc. The grammar design specification uses rmodel's reference evaluator.
See [SUPPORT.md](SUPPORT.md).

## Native specifications

A `specification` block joins vocabulary, rules, domains, and code references in one source. The top-level model is the default for claims and groundings.

```ideal
specification "delivery" {
  name = { en: "Delivery", ja: "配送" }
  model = "examples/delivery/model.project.json"

  domain "delivery" {
    name = { en: "Delivery", ja: "配送" }
    context "consumer" {
      name = { en: "Consumer", ja: "受信" }
      models = [worker]
    }
  }

  term "ack" {
    kind = state
    name = { en: "Acknowledgement", ja: "確認" }
    description = "A durable record of an acknowledged message."
  }

  rule #ACK-AFTER-WRITE {
    context = "consumer"
    text = { en: "Acknowledge after writing.", ja: "反映後に確認する。" }
    terms = ["ack"]
    claim DurableAck holds
  }

  grounding #delivery.replay {
    context = "consumer"
    implementation = { path: "examples/delivery/worker.ts", symbol: "consume" }
    test = { path: "examples/delivery/worker.test.ts", symbol: "replayDelivery" }
  }
}
```

Point a model project at this file with `"specification": "spec.ideal"`. It provides the domain memberships and vocabulary. Model declarations bind vocabulary IDs with `term "ack" for acked`. Paths inside specifications use the same root-relative convention as Pkl and JSON. An explicit path before a claim overrides the default model. Rules can include `clause "id" { ... }` blocks and a recorded `reviewed` revision. Terms support groups, aliases, excluded words, and model or code references.

`idealis-check spec-compile spec.ideal` emits the existing JSON contract. `idealis-check traceability spec.ideal --rule ACK-AFTER-WRITE` checks the linked model property. The [microblog example](../../examples/model-patterns/worker-microblog/spec.ideal) also opens directly in Studio.

### Split specifications and public behaviour

Put named imports before the `specification` block.

```ideal
import { rule #microblog.redelivery } from "./public.ideal"
import { domain #delivery, context #delivery-confirmation, term #delivery } from "./delivery.ideal"
```

Each file has its own `specification` block and default `model`. Its
references resolve against local declarations and the names listed in its
imports. Importing a domain includes its contents in the assembled
specification. To refer to a particular context from another file, import
that context by name. When an ID names more than one declaration kind,
qualify the import with `domain`, `context`, `term`, `rule`, or `grounding`.

Use `grounding #delivery.replay` to give an implementation and test link a
stable ID. Named groundings can be imported and indexed. Existing
`grounding { ... }` blocks still resolve through their enclosing specification
or context. Rules can retain a legacy ID when switching to the `#` spelling,
for example `rule #ACK-AFTER-WRITE`.

The assembled specification includes the selected declarations and the
dependencies they use. Transitive dependencies do not introduce names
into the importing file. Multiple imports from one file can select
different names. Unknown names, duplicate bindings and import cycles are
errors.

Use `#ID` with lowercase, hyphenated or dotted names for searchable IDs. IDs
stay the same when a declaration moves to another file. Contexts can contain
terms, rules, and groundings. Rules and groundings inherit the enclosing
context, and claims still resolve against the model they explicitly select.

The root can declare one `facade = "path/to/model.project.json"`. Its project
`exports` lists the public actions. Ordinary `claim` entries can check
standalone models, including explicit paths that override the local default.
`integration CHECK EXPECTATION` checks the facade. It needs a shared state
with write and read ports in different bounded contexts. Use a safety claim
with a reachability claim when the behaviour also needs a concrete witness.

```sh
idealis-check spec-compile examples/model-patterns/worker-microblog/spec.ideal
idealis-check spec-index examples/model-patterns/worker-microblog/spec.ideal '#delivery'
idealis-check spec-check examples/model-patterns/worker-microblog/spec.ideal --require-integration
```

`spec-index` includes source positions for specification definitions, uses, and
model-side bindings. It keys check names by model path and lists unresolved
models separately. `spec-check` runs the ordinary and integration claims and
reports witnesses and counterexamples. `--require-integration` rejects a
specification with no integration claims. See the [facade rules](../../examples/model-patterns/worker-microblog/public.ideal).

## Toolchain vocabulary

The TLA+ toolchain terms are authored in [toolchain.ideal](../../spec/toolchain.ideal).
`input`, `output`, and `compared_with` refer to term IDs in that vocabulary.
The parser resolves those IDs and checks the allowed roles. The compiled
specification JSON retains the references under `flow`. The main Pkl
specification imports the compiled vocabulary.

The same syntax can define model terms. The [lending dictionary](../../examples/model-patterns/library-membership/dictionary.ideal)
uses `kind = state` and `kind = entity`. Project manifests read the source
directly. The Pkl rules import its generated specification JSON.

```sh
just vocabulary spec/toolchain.ideal
just vocabulary spec/toolchain.ideal --uses safety-program
```

The second command lists producers, consumers, and tools that name the term
as a comparison target. `just spec-write` regenerates both vocabulary JSON
files before evaluating the main Pkl specification. `just spec-check` detects
stale generated vocabulary.

## Project translation policy

Set `localization` in the model project manifest.

```json
{
  "localization": {
    "required": ["en", "ja"],
    "fallback": ["en", "ja"]
  }
}
```

`required` checks the declared names, definitions, rule and clause text, and any
model or entity descriptions in the project. Use an empty list while drafting.
Both lists accept language tags such as `pt-BR`. In `.ideal` maps, quote tags
containing a hyphen. Tag matching is case-insensitive.
Write English before Japanese when both translations are present.

An untagged literal such as `name = "ACK"` is shared text. It does not fill the
required translations. Studio looks for the selected language, then shared text,
then the languages in `fallback` order. When it displays another language as a
fallback, it marks the selected translation as missing. An empty fallback list
turns off fallback to another language. By default no translations are required,
and Studio tries English and then Japanese for fallback. The existing Pkl
vocabulary export retains its bilingual JSON contract.

## Multiline text

Consecutive lines starting with `#|` form a string with line breaks. A single
space after each marker is optional. Use a bare `#|` for a blank line. In a
language map, the next language starts on its own line after the block.

```ideal
text = {
  en:
    #|Apply the post to the timeline.
    #|Acknowledge the delivery once the write is complete.
  ja:
    #|タイムラインへ反映する。
    #|反映が完了したら ACK する。
}
```

`idealis-check text-lint FILE.ideal` warns about prose lines over 140 characters
and excludes URL spans from the count. Studio also displays these warnings.

## Clause reviews

A rule with separately reviewable sentences can be declared as
`rule` with `clause` blocks in `.ideal`, or as `new s.ClauseRule` in Pkl.
Each clause has a local `id`, bilingual `text`, an optional model
`claim`, and an optional `reviewed` revision.

```sh
just clause-report
just clause-report RULE-ID path/to/spec.ideal
```

Without arguments, the command reports the shipment rule. The clause reviewer
uses the reference evaluator for standalone models. For composed projects,
`idealis-check traceability` reports the clause and its check verdict.
The review report lists the clauses needing
attention first, followed by the link status, correspondence review, and
fresh reference-evaluator result for each clause. After reviewing the
displayed sentence and its named check, record the current `revision`
in the clause's `reviewed` field. The report recalculates the model
checks every time. Its exit code indicates whether it produced a report.

A correspondence revision covers the clause and shared rule text,
referenced terminology, the checked formula, its expected verdict, and
the model's declarations, facts and scope. The current version uses
rmodel's parsed AST representation. An AST format change can require a
new review. Body and guard edits affect the model verdicts. Semantic
review determines whether the natural-language sentence and formula mean
the same thing.

## Evidence for adoption

`just adoption-evidence --pin CANDIDATE` prints the evaluation revision
for the idealis adoption rule. Record it when scheduling a comparison
or measurement. Use an immutable candidate identifier, such as the source
revision or artifact digest of the actual implementation under evaluation.
The evaluation revision also includes the current requirement and the
linked models' full behavior.

Comparison and measurement inputs each have a `revision` field with the
whole pinned object and an `outcome` field. For example, a comparison can
return `equivalent`, `diverges`, `empty`, `incomplete`, or `missing`.
A measurement can return `improved`, `unmeasured`, `no-gain`, or
`regressed`. Preserve the revision from the evidence producer at delivery.

```sh
just adoption-evidence --assess CANDIDATE comparison.json goal.json
just evidence-adoption-test
```

The assessment recomputes the current clause report. Its JSON returns
`ready` only when the clause review, model verdicts, comparison and
measurement satisfy the current candidate. The command's exit status
indicates whether it produced a report.

For the single-model adoption rule, the reference evaluator and rprob can
produce the comparison input directly:

```sh
just adoption-evidence --plan CANDIDATE 100000 > plan.json
just checker-receipts run plan.json reference > reference.json
just checker-receipts run plan.json rprob > rprob.json
just checker-receipts collect plan.json reference.json rprob.json > comparison.json
```

Both workers verify the pinned model's source digest and use the pinned
budget. The collector requires complete results from both workers on
that plan, with equal verdicts, witness depths, scope, declarations, and
action enablement. It reports missing, empty, incomplete, and diverging
comparisons separately. Repeated identical results count once.
Conflicting repeats keep the comparison incomplete.

The `rprob` performance workload also produces the goal input:

```sh
just rprob-goal-pin > revision.json
just rprob-goal .artifacts/goal-new revision.json
just rprob-goal-replay .artifacts/goal-new
```

Use the candidate from `revision.json` for the comparison plan. Pass
`.artifacts/goal-new/goal-evidence.json` as the goal input to
`adoption-evidence --assess`. The benchmark compares the reference
evaluator and rprob on the same 3×4 workload, with the executable and
model pinned before measuring. Noisy or invalid measurements produce
unmeasured evidence. See the [measurement evaluation](../../evals/iterations/0124-measured-goal.md).
