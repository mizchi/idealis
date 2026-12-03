import assert from "node:assert/strict";
import { test } from "node:test";
import { asString, Scheduler, vint, vstring } from "../src/index.js";

/** A counter whose increment awaits a gate between its read and its write. */
function racyCounter(scheduler) {
  let n = 0;
  return {
    reset() {
      n = 0;
    },
    async call(action) {
      if (asString(action) !== "inc") throw new Error("unknown action");
      const seen = n;
      await scheduler.gate();
      n = seen + 1;
      return vint(n);
    },
  };
}

const incs = (processes, length) =>
  Array.from({ length: processes }, () =>
    Array.from({ length }, () => vstring("inc")),
  );

const returns = (events) =>
  events
    .filter((e) => e.kind === "return")
    .map((e) => `p${e.process}.${e.index}=${e.observation.value}`)
    .sort();

test("the same seed and case give the same history", async () => {
  for (const seed of [1, 2, 3]) {
    const histories = [];
    for (let k = 0; k < 2; k++) {
      const scheduler = new Scheduler({ seed });
      const sut = racyCounter(scheduler);
      histories.push(
        JSON.stringify(await scheduler.run(incs(3, 3), sut.call, 7)),
      );
    }
    assert.equal(histories[0], histories[1], `seed ${seed}`);
  }
});

test("seeds and cases explore different interleavings", async () => {
  const outcomes = new Set();
  for (let c = 0; c < 32; c++) {
    const scheduler = new Scheduler({ seed: 1 });
    const sut = racyCounter(scheduler);
    outcomes.add(
      returns(await scheduler.run(incs(2, 1), sut.call, c)).join(" "),
    );
  }
  // A lost update (both see 1) and a serial outcome (1 then 2) both occur.
  assert.ok(outcomes.has("p0.0=1 p1.0=1"), [...outcomes].join(" | "));
  assert.ok(
    outcomes.has("p0.0=1 p1.0=2") || outcomes.has("p0.0=2 p1.0=1"),
    [...outcomes].join(" | "),
  );
});

test("the logical clock orders every action's invoke and return", async () => {
  const scheduler = new Scheduler({ seed: 5 });
  const sut = racyCounter(scheduler);
  const events = await scheduler.run(incs(3, 2), sut.call, 0);
  assert.equal(events.length, 3 * 2 * 2);
  const at = events.map((e) => {
    assert.match(e.at, /^(0|[1-9][0-9]*)$/);
    return Number(e.at);
  });
  assert.equal(new Set(at).size, at.length, "timestamps are distinct");
  for (let p = 0; p < 3; p++) {
    const mine = events
      .filter((e) => e.process === p)
      .sort((a, b) => Number(a.at) - Number(b.at));
    assert.deepEqual(
      mine.map((e) => `${e.index}${e.kind[0]}`),
      ["0i", "0r", "1i", "1r"],
      `process ${p} runs its actions in order`,
    );
  }
});

test("serial mode runs the processes one after another", async () => {
  const scheduler = new Scheduler({ seed: 1, mode: "serial" });
  const sut = racyCounter(scheduler);
  const events = await scheduler.run(incs(3, 2), sut.call, 0);
  const order = [...events]
    .sort((a, b) => Number(a.at) - Number(b.at))
    .map((e) => e.process);
  assert.deepEqual(order, [0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2]);
  assert.deepEqual(returns(events), [
    "p0.0=1",
    "p0.1=2",
    "p1.0=3",
    "p1.1=4",
    "p2.0=5",
    "p2.1=6",
  ]);
});

test("a process that throws fails the run", async () => {
  const scheduler = new Scheduler({ seed: 1 });
  await assert.rejects(
    scheduler.run(incs(2, 1), async (_a, p) => {
      await scheduler.gate();
      if (p === 1) throw new Error("boom");
      return vint(0);
    }),
    /boom/,
  );
});

test("an observation that is not a portable value fails the run", async () => {
  const scheduler = new Scheduler({ seed: 1 });
  await assert.rejects(
    scheduler.run(incs(1, 1), () => 3),
    /invalid observation/,
  );
});

test("an await that no gate can open is reported as a deadlock", async () => {
  const scheduler = new Scheduler({ seed: 1, idleTimeoutMs: 20 });
  await assert.rejects(
    scheduler.run(incs(2, 1), () => new Promise(() => {})),
    /deadlock/,
  );
});

test("work outside gates (microtasks, timers) still completes", async () => {
  const scheduler = new Scheduler({ seed: 3 });
  const events = await scheduler.run(incs(2, 2), async () => {
    await Promise.resolve();
    await new Promise((r) => setTimeout(r, 1));
    await scheduler.gate();
    return vint(0);
  });
  assert.equal(events.length, 8);
});

test("complete() opens gates in order until the call settles", async () => {
  const scheduler = new Scheduler();
  const sut = racyCounter(scheduler);
  assert.deepEqual(await scheduler.complete(() => sut.call(vstring("inc"))), {
    type: "int",
    value: "1",
  });
  assert.equal(await scheduler.complete(() => 7), 7);
  await assert.rejects(
    scheduler.complete(async () => {
      await scheduler.gate();
      throw new Error("late");
    }),
    /late/,
  );
});

test("reset() drops pending gates", async () => {
  const scheduler = new Scheduler();
  void scheduler.gate();
  void scheduler.gate();
  assert.equal(scheduler.pending, 2);
  scheduler.reset();
  assert.equal(scheduler.pending, 0);
});

test("options are validated", () => {
  assert.throws(() => new Scheduler({ mode: "random" }), /mode/);
  assert.throws(() => new Scheduler({ seed: -1 }), /seed/);
  assert.throws(() => new Scheduler({ idleTimeoutMs: 0 }), /idleTimeoutMs/);
});
