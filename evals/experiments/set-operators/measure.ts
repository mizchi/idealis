import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { reproductionInvariants } from "./sources.js";

const [before, after, java, jar] = process.argv.slice(2);
assert.ok(before && after, "usage: measure <before> <after> [<java> <jar>]");

const binaries: [string, string][] = [
  ["before", before],
  ["after", after],
];
const rows = 251;
const limit = 100;
const repeats = 3;

const source = (invariant: string) =>
  `---- MODULE seq_sets ----\nEXTENDS Integers, Sequences, FiniteSets\nVARIABLES a, b\nRows(x) == {<<i, x, i + x>> : i \\in 0..${rows - 1}}\nInit == a = 0 /\\ b = 0\nNext == \\/ a < ${limit} /\\ a' = a + 1 /\\ b' = b\n        \\/ b < ${limit} /\\ b' = b + 1 /\\ a' = a\nInv == ${invariant}\n====\n`;

const config = "INIT Init\nNEXT Next\nINVARIANT Inv\nCHECK_DEADLOCK FALSE\n";

const cpu = (command: string, args: string[], input?: string, cwd?: string) => {
  const run = spawnSync("/usr/bin/time", ["-p", command, ...args], {
    input,
    cwd,
    encoding: "utf8",
    maxBuffer: 1 << 28,
  });
  assert.equal(run.status, 0, run.stderr);
  const user = Number(/^user (\S+)$/m.exec(run.stderr)?.[1]);
  return { user, stdout: run.stdout };
};

console.log("variant\tbinary\trun\tuser_s\tstates\tgenerated\twork");
const directory = mkdtempSync(join(tmpdir(), "set-operators-measure-"));
for (const [name, invariant] of Object.entries(reproductionInvariants)) {
  const request =
    JSON.stringify({
      version: 1,
      request: {
        kind: "check-tla",
        source: source(invariant),
        config,
        bounds: {
          maxDepth: 4294967295,
          maxStates: 10000000,
          maxWork: 9007199254740991,
        },
        irVersion: 2,
      },
    }) + "\n";
  for (let run = 1; run <= repeats; run++)
    for (const [label, binary] of binaries) {
      const { user, stdout } = cpu(binary, [], request);
      const result = JSON.parse(stdout.slice(0, stdout.indexOf("\n"))).result;
      assert.equal(result.status, "complete");
      console.log(
        [
          name,
          label,
          run,
          user,
          result.states,
          result.generated,
          result.work,
        ].join("\t"),
      );
    }
  if (java && jar) {
    writeFileSync(join(directory, "seq_sets.tla"), source(invariant));
    writeFileSync(
      join(directory, "seq_sets.cfg"),
      config.replace("CHECK_DEADLOCK FALSE\n", ""),
    );
    for (let run = 1; run <= repeats; run++) {
      const { user } = cpu(
        java,
        [
          "-cp",
          jar,
          "tlc2.TLC",
          "-deadlock",
          "-workers",
          "1",
          "-metadir",
          join(directory, `states-${name}-${run}`),
          "seq_sets.tla",
        ],
        undefined,
        directory,
      );
      console.log([name, "tlc", run, user, "", "", ""].join("\t"));
    }
  }
}
