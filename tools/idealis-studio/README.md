# Idealis Studio

```sh
just studio
```

Open http://127.0.0.1:4317. The default workspace is the [Worker microblog](../../examples/model-patterns/worker-microblog/).
To open another workspace, pass an `.ideal` model or composition path and optionally a `.spec.ideal` or spec JSON path.
Paths in spec claims are relative to the repository root. Studio looks for a sibling `<name>.spec.ideal` (so `model.project.ideal` pairs with `model.spec.ideal`) or `spec.json`. An explicit third argument selects the specification to display.

```sh
just studio examples/model-patterns/autosave/autosave.ideal examples/model-patterns/autosave/spec.json
IDEALIS_STUDIO_PORT=4318 just studio
```

- **モデル関係図** opens by default. It uses ELK to arrange models in layers, route arrows, and reserve room for Japanese and English labels. It compares horizontal and vertical layouts with right-angle and diagonal routes. It prioritizes non-overlapping cards and labels, then scores bends, backtracking, crossings, wire length, and canvas extent. Large graphs keep readable dimensions at 100%. Use **全体表示** to see the full layout. At small scales, descriptions and edge labels reappear as you zoom in. A details panel opens when you select a model or connection. Arrows follow shared state from writing models to reading models. Arrow labels use linked vocabulary in the selected language, or the state name. Select a label to inspect the connection. Select a node or filter by state to inspect its connections. Nodes whose files changed since startup show a marker. Scroll the mouse wheel over the graph to zoom at the pointer. Drag the canvas background to pan. Click the zoom percentage to reset the scale and position.
- **モデルと仕様** follows links between natural-language rules and model checks in both directions. For composed projects, a component opens its read/write ports and the components on the other end.
- **差分プレビュー** compares saved source and model declarations against the startup snapshot, including untracked files. The snapshot lasts until the server restarts. A parser error leaves the raw diff available and suspends declaration comparison.
- **現在のモデルを検査** runs the selected check with a 200,000-state budget. When the checker returns a trace, you can inspect its commands. A saved change invalidates the previous result.

## From design to implementation

Open **設計** to browse domains, bounded contexts, vocabulary, state machines, rules, and implementation references together. A context can use terms that the specification binds to model declarations with `model = [{ path, name }]`, or terms from the natural-language rules assigned to that context.

Use the [domain specification guide](../../docs/specification.md) to author
contexts, terms, rules, and groundings. Open a component to follow its
membership back to the definition. Open a behavior to see its guard and
state updates. Studio reports unresolved source references and membership
drift when refreshing the workspace.

## Domain boundaries

The canvas shows named model instances inside their domains. Models outside a
declared domain remain visible. Connections that cross a boundary show their
source and destination domains in the inspector. Use **全体表示** to see the
entire application.

## Model state

Cards show counts for internal, shared, and single-model project states. Select a card to see the names, type shapes, and each port's read or write access.

- **内部状態** is declared inside a model's namespace. Its name and owner are taken from the checked source.
- **共有状態** is a project variable bound by ports in two or more distinct models. Select a state in the inspector to highlight its connections and every model using it.
- **プロジェクト状態** includes project variables bound by only one model, such as the sample's Queue `pending`. It appears as **単独** on that model's card.

## Model descriptions

Use the language switch to preview descriptions. Select a card to read the
full text. Saving an edit refreshes the card and the diff preview. Studio
reports prose width warnings with the file and line. The composition and source
syntax are documented under [説明と翻訳を書く](../../docs/specification.md#説明と翻訳を書く).
The checker exports this metadata alongside the checked model through
`generate MODEL source-view --spec SPEC`. The specification names the model; the model does not name its specification.

The server listens on loopback and reads files from the selected workspace. The preview displays source and declaration changes. For behavioral evidence, run the corresponding model check or the repository's implementation conformance tests.

Use `just studio-test` to test changes in a temporary workspace and in Chromium. Install the workspace Chromium with `pnpm exec playwright install chromium` if needed.
