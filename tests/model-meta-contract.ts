import assert from "node:assert/strict";
import {
  defineModelMeta,
  extractModelMeta,
  ModelMetaError,
} from "../packages/idealis/src/model-meta.js";

export const registerModelMetaContract = (
  test: (name: string, run: () => void | Promise<void>) => unknown,
): void => {
  test("model metadata is read from source without running it", () => {
    const source = `
// export const meta = { name: "commented-out" };
import type { Model } from "@mizchi/idealis";
const label = "export const meta = { name: 'in a string' }";
/**
 * Clause 4.2: a granted lock has one owner.
 */
export const meta = defineModelMeta({
  name: "fifo-mutex",
  'description': 'FIFO mutex with three clients',
  clauses: ["4.2", \`4.3\`],
  source: { observation: "locked, granted", weight: -1.5e2, final: true },
  owner: null, // trailing comment
} as const);
throw new Error("never executed");
export const model: Model<never, never, never> = { name: meta.name } as never;
`;
    assert.deepEqual(extractModelMeta(source), {
      name: "fifo-mutex",
      description: "FIFO mutex with three clients",
      clauses: ["4.2", "4.3"],
      source: { observation: "locked, granted", weight: -150, final: true },
      owner: null,
    });
    assert.deepEqual(
      extractModelMeta(
        'export const meta: ModelMeta = { name: "a\\"b\\u00e9" } satisfies ModelMeta;',
      ),
      { name: 'a"bé' },
    );
    assert.equal(extractModelMeta("export const model = {};"), undefined);
    assert.equal(
      extractModelMeta("const meta = { name: 'not exported' };"),
      undefined,
    );
  });

  test("model metadata that is not a static literal is an error", () => {
    for (const source of [
      "export const meta = { name: computeName() };",
      "export const meta = { name: `x${y}` };",
      "export const meta = { ...base, name: 'x' };",
      "export const meta = { [key]: 'x', name: 'x' };",
      "export const meta = { name };",
      "export const meta = { description: 'no name' };",
      "export const meta = { name: 1 };",
      "export const meta = { name: 'x', name: 'y' };",
      "export const meta = { name: 'x' ",
      "export const meta = ['x'];",
      "export const meta = { name: 'a' };\nexport const meta = { name: 'b' };",
    ])
      assert.throws(() => extractModelMeta(source), ModelMetaError, source);
  });

  test("defineModelMeta keeps literal types and values", () => {
    const meta = defineModelMeta({ name: "x", tags: ["a"] } as const);
    const name: "x" = meta.name;
    assert.equal(name, "x");
    assert.throws(
      () => defineModelMeta({ name: "" }),
      ModelMetaError,
      "an empty name is rejected",
    );
  });
};
