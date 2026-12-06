import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { zstdCompressSync } from "node:zlib";
import type {
  ColumnarFiniteModel,
  FiniteModel,
} from "../packages/idealis/src/contracts.js";
import {
  decodeFiniteModel,
  encodeFiniteModel,
} from "../packages/idealis/src/finite-node.js";
import {
  compactFiniteModel,
  encodeColumnarFiniteModel,
  parseColumnarFiniteModel,
  parseFiniteModel,
  stringifyFiniteModel,
} from "../packages/idealis/src/finite.js";

const fixture = async (name: string): Promise<FiniteModel> =>
  parseFiniteModel(
    JSON.parse(await readFile(`fixtures/finite-model/${name}`, "utf8")),
  );

const fixtures = async (): Promise<FiniteModel[]> => [
  await fixture("durable-counter.v1.json"),
  await fixture("branching.v1.json"),
];

const columnar = async (): Promise<ColumnarFiniteModel> =>
  encodeColumnarFiniteModel(await fixture("durable-counter.v1.json"));

export const registerFiniteColumnarContract = (
  test: (name: string, run: () => void | Promise<void>) => unknown,
): void => {
  test("columnar encoding round-trips every fixture, from either encoding", async () => {
    for (const model of await fixtures()) {
      assert.deepEqual(
        parseColumnarFiniteModel(encodeColumnarFiniteModel(model)),
        model,
      );
      assert.deepEqual(
        parseColumnarFiniteModel(
          encodeColumnarFiniteModel(compactFiniteModel(model)),
        ),
        model,
      );
    }
  });

  test("columnar encoding keeps one column per field and relative targets", async () => {
    const model = await fixture("durable-counter.v1.json");
    const encoded = encodeColumnarFiniteModel(model);
    assert.equal(encoded.format, "modelt.finite-model-columnar");
    assert.equal(encoded.version, 1);
    const edges = model.states.reduce((n, s) => n + s.transitions.length, 0);
    assert.equal(encoded.keys.length, model.states.length);
    assert.equal(encoded.degrees.length, model.states.length);
    assert.equal(encoded.actions.length, edges);
    assert.equal(encoded.targets.length, edges);
    assert.equal(encoded.observations.length, edges);
    const compact = compactFiniteModel(model);
    let edge = 0;
    compact.states.forEach(([, , transitions], source) => {
      for (const [, target] of transitions)
        assert.equal(encoded.targets[edge++], target - source);
    });
  });

  test("malformed columnar input is rejected, not repaired", async () => {
    const good = await columnar();
    const bad: unknown[] = [
      null,
      { ...good, format: "modelt.finite-model" },
      { ...good, version: 2 },
      { ...good, degrees: good.degrees.slice(1) },
      { ...good, actions: good.actions.slice(1) },
      { ...good, actions: [...good.actions, 0] },
      { ...good, observations: [...good.observations, 0] },
      { ...good, targets: good.targets.map((t, i) => (i === 0 ? t + 1e6 : t)) },
      { ...good, targets: good.targets.map((t, i) => (i === 0 ? 0.5 : t)) },
      { ...good, degrees: good.degrees.map((d, i) => (i === 0 ? -1 : d)) },
      { ...good, extra: 1 },
      { ...good, keys: good.keys.map(() => good.keys[0]) },
    ];
    for (const value of bad)
      assert.throws(
        () => parseColumnarFiniteModel(value),
        JSON.stringify(value)?.slice(0, 80),
      );
  });

  test("zstd artifacts decode back to the same model", async () => {
    for (const model of await fixtures()) {
      const bytes = encodeFiniteModel(model);
      assert.deepEqual([...bytes.subarray(0, 4)], [0x28, 0xb5, 0x2f, 0xfd]);
      assert.deepEqual(decodeFiniteModel(bytes), model);
    }
  });

  test("decode also reads plain v1, compact and columnar JSON", async () => {
    const model = await fixture("durable-counter.v1.json");
    const utf8 = (text: string) => new TextEncoder().encode(text);
    for (const text of [
      stringifyFiniteModel(model),
      stringifyFiniteModel(model, { encoding: "compact" }),
      JSON.stringify(encodeColumnarFiniteModel(model)),
    ])
      assert.deepEqual(decodeFiniteModel(utf8(text)), model);
    assert.deepEqual(
      decodeFiniteModel(zstdCompressSync(utf8(stringifyFiniteModel(model)))),
      model,
    );
  });

  test("zstd output is smaller than the compact text it replaces", async () => {
    const model = await fixture("durable-counter.v1.json");
    assert.ok(
      encodeFiniteModel(model).length <
        stringifyFiniteModel(model, { encoding: "compact" }).length / 4,
    );
  });

  test("decoding stops at the size limit instead of inflating without bound", async () => {
    const bytes = encodeFiniteModel(await fixture("durable-counter.v1.json"));
    assert.throws(() => decodeFiniteModel(bytes, { maxBytes: 64 }));
  });

  test("bytes that are neither zstd nor a finite model are rejected", () => {
    for (const bytes of [
      new Uint8Array([]),
      new TextEncoder().encode("not json"),
      new Uint8Array([0x28, 0xb5, 0x2f, 0xfd, 0, 0, 0]),
    ])
      assert.throws(() => decodeFiniteModel(bytes));
  });
};
