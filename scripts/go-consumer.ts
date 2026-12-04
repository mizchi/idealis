import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import {
  copyFile,
  mkdir,
  mkdtemp,
  readdir,
  readFile,
  writeFile,
} from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { compileFiniteModel } from "../packages/idealis/src/finite.js";

const consumer = await mkdtemp(join(tmpdir(), "idealis-go-consumer-"));
await mkdir(join(consumer, "sdk"));
for (const file of await readdir("adapters/go")) {
  if (
    file.endsWith("_test.go") ||
    (!["go.mod", "go.sum", "LICENSE"].includes(file) && !file.endsWith(".go"))
  )
    continue;
  await copyFile(join("adapters/go", file), join(consumer, "sdk", file));
}
await mkdir(join(consumer, "sdk", "testkit"));
for (const file of await readdir("adapters/go/testkit")) {
  if (!file.endsWith(".go") || file.endsWith("_test.go")) continue;
  await copyFile(
    join("adapters/go/testkit", file),
    join(consumer, "sdk", "testkit", file),
  );
}
await copyFile(
  "crates/idealis-core/target/wasm32-unknown-unknown/release/idealis_core.wasm",
  join(consumer, "idealis-core.wasm"),
);
const example = (await readFile("docs/go-adapter.md", "utf8")).match(
  /```go\n([\s\S]*?)\n```/,
)?.[1];
assert.ok(example, "Go usage example is missing");
await writeFile(join(consumer, "main.go"), example);
const toggle = compileFiniteModel<boolean, string, boolean>(
  {
    name: "toggle",
    initial: () => [{ state: false, observation: false }],
    actions: () => ["toggle"],
    step: (state, action) =>
      action === "toggle" ? [{ state: !state, observation: !state }] : [],
    key: String,
  },
  { maxDepth: 2, maxStates: 2 },
);
assert.ok(toggle.model);
await writeFile(join(consumer, "toggle.json"), JSON.stringify(toggle.model));
await writeFile(
  join(consumer, "go.mod"),
  `module idealis-consumer

go 1.25.0

require github.com/mizchi/idealis/adapters/go v0.0.0

replace github.com/mizchi/idealis/adapters/go => ./sdk
`,
);
await writeFile(
  join(consumer, "consumer_test.go"),
  `package main

import (
  "context"
  _ "embed"
  "testing"
  idealis "github.com/mizchi/idealis/adapters/go"
)

func TestStandalone(t *testing.T) {
  ctx := context.Background()
  core, err := idealis.New(ctx, wasm)
  if err != nil { t.Fatal(err) }
  defer core.Close(ctx)
  input, err := idealis.ValueOf(uint64(18446744073709551615))
  if err != nil { t.Fatal(err) }
  actual, err := core.Canonicalize(ctx, input)
  if err != nil { t.Fatal(err) }
  if string(actual) != string(input) { t.Fatalf("lost integer precision: %s", actual) }
  ranges, err := core.DeletionCandidates(ctx, 3)
  if err != nil || len(ranges) == 0 { t.Fatalf("no shrink candidates: %v", err) }
  loaded, err := core.LoadModel(ctx, model)
  if err != nil { t.Fatal(err) }
  defer loaded.Close(ctx)
  initial, _ := idealis.ValueOf(false)
  toggle, _ := idealis.ValueOf("toggle")
  observed, _ := idealis.ValueOf(true)
  history := idealis.ConcurrentHistory{Format:"modelt.concurrent-history",Version:1,Model:"toggle",Initial:initial,Events:[]idealis.HistoryEvent{{Kind:"invoke",ID:"a",Action:toggle},{Kind:"return",ID:"a",Observation:observed}}}
  checked, err := loaded.CheckHistory(ctx,history,100)
  if err != nil || checked.Status != "linearizable" { t.Fatalf("loaded history: %+v %v",checked,err) }
}
`,
);
await writeFile(
  join(consumer, "testkit_test.go"),
  `package main

import (
  "context"
  "testing"
  idealis "github.com/mizchi/idealis/adapters/go"
  "github.com/mizchi/idealis/adapters/go/testkit"
)

func TestTestkitEdgeCover(t *testing.T) {
  core := testkit.Core(t, "idealis-core.wasm")
  suite := testkit.NewSuite(t, core, testkit.Artifact(t, ".", "toggle"))
  newDriver := func() idealis.Driver {
    enabled := false
    return idealis.Driver{
      Reset: func(context.Context) (idealis.Value, error) { enabled = false; return idealis.ValueOf(enabled) },
      Step: func(context.Context, idealis.Value) (idealis.Value, error) { enabled = !enabled; return idealis.ValueOf(enabled) },
    }
  }
  report, err := suite.CheckEdges(context.Background(), newDriver, 0)
  if err != nil { t.Fatal(err) }
  if report.Checked == 0 || report.Matched() != report.Checked { t.Fatalf("edge cover: %+v", report) }
  testkit.RequireMatched(t, report)
}
`,
);
const options = {
  cwd: consumer,
  env: { ...process.env, CGO_ENABLED: "0", GOPROXY: "off", GOSUMDB: "off" },
};
execFileSync("go", ["mod", "tidy"], options);
const output = execFileSync("go", ["test", "-count=1", "./..."], options)
  .toString()
  .trim();
assert.match(output, /ok\s+idealis-consumer/);
const exampleOutput = execFileSync("go", ["run", "."], options)
  .toString()
  .trim();
assert.equal(exampleOutput, "matched");
const result = {
  status: "complete",
  consumer,
  cgo: false,
  sdk: "copied standalone module",
  output,
  exampleOutput,
  wasmSha256: JSON.parse(await readFile(".artifacts/go/fixtures.json", "utf8"))
    .wasmSha256,
};
await mkdir(".artifacts/go", { recursive: true });
await writeFile(
  ".artifacts/go/consumer-result.json",
  `${JSON.stringify(result, null, 2)}\n`,
);
console.log(JSON.stringify(result));
