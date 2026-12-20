import assert from "node:assert/strict";
import { cp, mkdir, mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import test from "node:test";
import { createWorkspace } from "../../tools/idealis-studio/workspace.mjs";

const example = "examples/model-patterns/worker-microblog";
const model = join(example, "model.project.ideal");
const spec = join(example, "model.spec.ideal");
const checker = resolve("crates/idealis-check/target/debug/idealis-check");

test("Studio links rules to checks and previews saved edits against the startup snapshot", async (t) => {
  const root = await mkdtemp(join(tmpdir(), "idealis-studio-test-"));
  t.after(() => rm(root, { recursive: true, force: true }));
  await cp(example, join(root, example), { recursive: true });
  const runtime = "tests/model-patterns/worker-microblog-runtime.test.ts";
  await mkdir(join(root, "tests/model-patterns"), { recursive: true });
  await cp(runtime, join(root, runtime));
  const workspace = await createWorkspace({ root, model, spec, checker });
  const start = await workspace.refresh();
  assert.deepEqual(start.preview.files, []);
  assert.equal(start.current.name, "WorkerMicroblog");
  const ack = start.current.rules.find(
    (rule) => rule.id === "MICROBLOG-ACK-AFTER-WRITE",
  );
  assert.deepEqual(ack.claims, [
    { model, check: "AckAfterWrite", expect: "holds", resolved: true },
  ]);
  assert.ok(
    start.current.components
      .find(({ name }) => name === "queue")
      .ports.some(({ state }) => state === "ackRequests"),
  );

  const docs = join(root, example, "timeline.component.ideal");
  const documented = await readFile(docs, "utf8");
  await writeFile(
    docs,
    documented.replace(
      "Checks current follows on read.",
      "Rereads the follow relation.",
    ),
  );
  const descriptionEdit = await workspace.refresh();
  const timeline = descriptionEdit.current.components.find(
    ({ name }) => name === "timeline",
  );
  assert.equal(
    timeline.description.en,
    "Creates timeline rows on first delivery.\nRereads the follow relation.",
  );
  assert.deepEqual(descriptionEdit.preview.symbols, [
    { kind: "component", name: "timeline", status: "modified" },
  ]);
  assert.deepEqual(descriptionEdit.current.checks, start.current.checks);
  await writeFile(docs, documented);

  const source = await readFile(
    join(root, example, "consumer.component.ideal"),
    "utf8",
  );
  await writeFile(
    join(root, example, "consumer.component.ideal"),
    source.replace("      p in applied,\n", ""),
  );
  const changed = await workspace.refresh();
  assert.ok(
    changed.preview.symbols.some(
      ({ kind, name }) => kind === "action" && name === "consumer_requestAck",
    ),
  );
  assert.match(changed.preview.files[0].patch, /-      p in applied,/);
  const evidence = await workspace.witness("AckAfterWrite", changed.revision);
  assert.equal(evidence.verdict, "violated");
  assert.equal(evidence.trace.commands.at(-1).kind, "queue_ack");

  await writeFile(
    join(root, example, "consumer.component.ideal"),
    "broken syntax",
  );
  const invalid = await workspace.refresh();
  assert.ok(invalid.current.diagnostics.some(({ area }) => area === "model"));
  assert.equal(invalid.preview.symbols, null);
  assert.match(invalid.preview.files[0].patch, /\+broken syntax/);
  await assert.rejects(
    workspace.witness("AckAfterWrite", changed.revision),
    /変更/,
  );

  await writeFile(join(root, example, "consumer.component.ideal"), source);
  const specSource = await readFile(join(root, spec), "utf8");
  await writeFile(
    join(root, spec),
    specSource.replace("claim #AckAfterWrite", "claim #MissingCheck"),
  );
  const unlinked = await workspace.refresh();
  assert.ok(
    unlinked.preview.symbols.some(
      ({ kind, name }) => kind === "rule" && name === ack.id,
    ),
  );
  assert.equal(
    unlinked.current.rules.find(({ id }) => id === ack.id).claims[0].resolved,
    false,
  );
  assert.equal(
    unlinked.current.checks.find(({ name }) => name === "AckAfterWrite").rules
      .length,
    0,
  );
});

test("Studio resolves descriptor ports independently for instances of the same component", async () => {
  const project =
    "examples/model-patterns/offline-merge/two-stores/model.project.ideal";
  const workspace = await createWorkspace({
    root: process.cwd(),
    model: project,
    checker,
  });
  const { current } = await workspace.refresh();
  assert.deepEqual(current.diagnostics, []);
  const { connections } =
    await import("../../tools/idealis-studio/topology.js");
  assert.deepEqual(connections(current.components), [
    { from: "east", to: "eastDelivery", states: ["eastReceipt"] },
    { from: "west", to: "westDelivery", states: ["westReceipt"] },
  ]);
});

test("Studio previews domain membership changes and reports invalid assignments", async (t) => {
  const root = await mkdtemp(join(tmpdir(), "idealis-domain-test-"));
  t.after(() => rm(root, { recursive: true, force: true }));
  await cp(example, join(root, example), { recursive: true });
  const runtime = "tests/model-patterns/worker-microblog-runtime.test.ts";
  await mkdir(join(root, "tests/model-patterns"), { recursive: true });
  await cp(runtime, join(root, runtime));
  const workspace = await createWorkspace({ root, model, spec, checker });
  const start = await workspace.refresh();
  assert.equal(start.current.graph.domains.length, 4);
  assert.equal(start.current.contextMemberships.relay.domain, "delivery");
  assert.equal(
    start.current.contextMemberships.relay.context,
    "delivery-queue",
  );
  assert.equal(
    start.current.contextMemberships.relay.source,
    join(example, "delivery.spec.ideal"),
  );
  assert.ok(
    start.current.graph.width > start.current.graph.height,
    "grouped models flow horizontally",
  );
  const states = new Map(
    start.current.stateCatalog.map((state) => [state.name, state]),
  );
  assert.equal(states.get("timeline_appliedOnInitial").owner, "timeline");
  assert.equal(
    states.get("timeline_appliedOnInitial").localName,
    "appliedOnInitial",
  );
  assert.equal(states.get("timeline_appliedOnInitial").kind, "internal");
  assert.equal(states.get("inFlight").kind, "shared");
  assert.deepEqual(
    states.get("inFlight").ports.map(({ model, access }) => [model, access]),
    [
      ["queue", "write"],
      ["timeline", "read"],
      ["consumer", "read"],
    ],
  );
  assert.equal(states.get("pending").kind, "project");

  const graph = start.current.graph;
  for (const member of graph.nodes) {
    const boundary = graph.domains.find(({ id }) => id === member.domain);
    assert.ok(boundary);
    assert.ok(member.x >= boundary.x && member.y >= boundary.y);
    assert.ok(member.x + member.width <= boundary.x + boundary.width);
    assert.ok(member.y + member.height <= boundary.y + boundary.height);
  }

  const path = join(root, spec);
  const before = await readFile(path, "utf8");
  const deliveryPath = join(root, example, "delivery.spec.ideal");
  const deliverySource = await readFile(deliveryPath, "utf8");
  const withoutRelay = deliverySource.replace(
    "models = [#relay, #queue]",
    "models = [#queue]",
  );
  await writeFile(deliveryPath, withoutRelay);
  const unassigned = await workspace.refresh();
  assert.ok(
    unassigned.current.diagnostics.some(({ message }) =>
      /membership drift for model relay.*has no assigned context/.test(message),
    ),
  );
  const moved = before.replace(
    "models = [#posts]",
    "models = [#posts, #relay]",
  );
  await writeFile(path, moved);
  const drift = await workspace.refresh();
  assert.ok(
    drift.current.diagnostics.some(({ message }) =>
      /relay\.component\.ideal:6:3:.*membership drift.*delivery.*delivery-queue.*publishing/.test(
        message,
      ),
    ),
  );
  const relay = join(root, example, "relay.component.ideal");
  await writeFile(
    relay,
    (await readFile(relay, "utf8")).replace(
      "belongs_to #delivery #delivery-queue",
      "belongs_to #publishing #publishing",
    ),
  );
  const preview = await workspace.refresh();
  assert.equal(preview.current.contextMemberships.relay.domain, "publishing");
  assert.equal(preview.current.contextMemberships.relay.context, "publishing");
  assert.ok(
    preview.preview.symbols.some(
      ({ kind, name }) => kind === "domain" && name === "publishing",
    ),
  );
  assert.equal(
    preview.current.graph.edges.find(
      ({ from, to }) => from === "posts" && to === "relay",
    ).crossDomain,
    false,
  );
  await writeFile(
    path,
    moved.replace("models = [#users]", "models = [#users, #relay]"),
  );
  const invalid = await workspace.refresh();
  assert.ok(
    invalid.current.diagnostics.some(({ message }) =>
      /relay.*assigned more than once/.test(message),
    ),
  );
  assert.equal(invalid.preview.symbols, null);
});

test("the design view traces a bounded context and detects a changed implementation reference", async (t) => {
  const root = await mkdtemp(join(tmpdir(), "idealis-design-test-"));
  t.after(() => rm(root, { recursive: true, force: true }));
  await cp(example, join(root, example), { recursive: true });
  const runtime = "tests/model-patterns/worker-microblog-runtime.test.ts";
  await mkdir(join(root, "tests/model-patterns"), { recursive: true });
  await cp(runtime, join(root, runtime));
  const workspace = await createWorkspace({ root, model, spec, checker });
  const { current } = await workspace.refresh();
  const publicFile = join(example, "public.spec.ideal");
  assert.equal(current.ruleSources["microblog.redelivery"].file, publicFile);
  const publicRule = current.rules.find(
    ({ id }) => id === "microblog.redelivery",
  );
  assert.ok(
    publicRule.claims.every(
      ({ integration, resolved }) => integration && resolved,
    ),
  );
  const publicPath = join(root, publicFile);
  const publicSource = await readFile(publicPath, "utf8");
  await writeFile(
    publicPath,
    publicSource.replace(
      "integration #ReplayKeepsRows",
      "integration #MissingReplayCheck",
    ),
  );
  const importedEdit = await workspace.refresh();
  assert.ok(importedEdit.preview.files.some(({ name }) => name === publicFile));
  assert.equal(
    importedEdit.current.rules.find(({ id }) => id === publicRule.id).claims[0]
      .resolved,
    false,
  );
  await writeFile(publicPath, publicSource);
  const delivery = current.design.domains.find(({ id }) => id === "delivery");
  const context = delivery.contexts.find(
    ({ id }) => id === "delivery-confirmation",
  );
  assert.deepEqual(context.models, ["consumer"]);
  assert.deepEqual(context.actions, ["consumer_requestAck"]);
  assert.ok(context.terms.includes("ack-request"));
  assert.ok(context.rules.includes("MICROBLOG-ACK-AFTER-WRITE"));
  assert.ok(
    context.groundings.some(
      ({ implementation, test }) =>
        implementation.symbol === "queue" &&
        implementation.resolved &&
        test.resolved,
    ),
  );
  assert.ok(
    current.terms
      .find(({ id }) => id === "ack-request")
      .model.some(({ name }) => name === "ackRequests"),
  );
  const path = join(root, spec);
  const document = await readFile(path, "utf8");
  await writeFile(
    path,
    document.replace("symbol: #queue", "symbol: #missingQueueHandler"),
  );
  const changed = await workspace.refresh();
  assert.ok(
    changed.current.design.issues.some((issue) =>
      issue.includes("missingQueueHandler"),
    ),
  );
  assert.ok(changed.preview.files.some(({ name }) => name === spec));
  assert.ok(
    changed.current.checks.some(({ name }) => name === "AckAfterWrite"),
  );
});
