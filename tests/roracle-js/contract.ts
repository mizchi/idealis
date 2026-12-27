import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { readFile } from "node:fs/promises";
import type { runSession } from "./session.js";

type Session = Awaited<ReturnType<typeof runSession>>;

export const wasmFile =
  "crates/roracle/target/wasm32-unknown-unknown/release/roracle.wasm";

export const assertSession = async (session: Session) => {
  // Written by the Rust test in crates/roracle/tests/host_parity.rs.
  const expected = JSON.parse(
    await readFile("crates/roracle/tests/fixtures/host-parity.json", "utf8"),
  );
  assert.deepEqual(session.reports, expected);

  const output = execFileSync("crates/roracle/target/release/roracle", {
    input: session.exchanges
      .map(({ request }) => `${JSON.stringify(request)}\n`)
      .join(""),
    encoding: "utf8",
    maxBuffer: 1 << 28,
  });
  const native = output.trimEnd().split("\n");
  assert.equal(native.length, session.exchanges.length);
  for (const [index, line] of native.entries())
    assert.deepEqual(JSON.parse(line), {
      kind: "checked",
      report: session.exchanges[index]?.report,
    });

  assert.deepEqual(session.replayed, session.checked);
  assert.deepEqual(
    session.checked.cases.map((entry) =>
      entry.comparisons.map(({ status }) => status),
    ),
    [
      ["matched", "matched", "error", "error", "invalid"],
      ["mismatch", "matched", "error", "error", "invalid"],
      ["unknown", "unknown", "error", "error", "unknown"],
    ],
  );
  assert.equal(session.stable, true);
  assert.equal(session.real.status, "matched");
  for (const target of session.real.cases[0]?.measurements ?? []) {
    assert.equal(target.samples.length, 3);
    assert.ok(target.samples.every((sample) => (sample.kernel_ns ?? 0) > 0));
    assert.deepEqual(target.samples[0]?.spans?.[0]?.name, "copy");
  }
};
