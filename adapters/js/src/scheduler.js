// A single-threaded cooperative scheduler for the `run` op of the stdio
// driver protocol (docs/stdio-driver.md#並行実行---concurrent).
//
// Each logical process is an async function; all of them start together.
// Every point where the SUT awaits `scheduler.gate()` parks that process, and
// the scheduler opens the parked gates one at a time, choosing with a seeded
// xorshift32. Each action also waits on a gate before its invoke, so the
// scheduler decides when every action starts. `at` comes from a logical clock
// that ticks on every invoke and return: the invoke is stamped before the SUT
// is called and the return after the response arrives, which is what the host
// requires. With every await of the SUT going through gates (or settling
// within microtasks), the history depends only on (seed, case).
import { canonicalize } from "./value.js";

const MODES = new Set(["seeded", "serial"]);

const settle = () => new Promise((resolve) => setImmediate(resolve));

function xorshift32(state) {
  let x = state >>> 0 || 0x9e3779b9;
  return () => {
    x ^= x << 13;
    x >>>= 0;
    x ^= x >>> 17;
    x ^= x << 5;
    x >>>= 0;
    return x;
  };
}

const message = (e) => (e instanceof Error ? e.message : String(e));

export class Scheduler {
  #gates = [];
  #seed;
  #mode;
  #idleTimeoutMs;

  /**
   * @param {{ seed?: number, mode?: "seeded" | "serial", idleTimeoutMs?: number }} [options]
   *   seed: mixed with the case number to pick gates (default 1).
   *   mode: "seeded" interleaves the processes; "serial" runs them one after
   *   another, each to completion (a control that is always linearizable for a
   *   correct model).
   *   idleTimeoutMs: how long the scheduler waits, with no gate parked and the
   *   processes unfinished, for work outside gates (timers, I/O) before it
   *   reports a deadlock (default 2000).
   */
  constructor(options = {}) {
    const { seed = 1, mode = "seeded", idleTimeoutMs = 2000 } = options;
    if (!Number.isInteger(seed) || seed < 0 || seed > 0xffffffff) {
      throw new RangeError("Scheduler: seed must be an integer in [0, 2^32)");
    }
    if (!MODES.has(mode)) {
      throw new RangeError('Scheduler: mode must be "seeded" or "serial"');
    }
    if (!(idleTimeoutMs > 0)) {
      throw new RangeError("Scheduler: idleTimeoutMs must be positive");
    }
    this.#seed = seed;
    this.#mode = mode;
    this.#idleTimeoutMs = idleTimeoutMs;
  }

  /** The number of parked gates. */
  get pending() {
    return this.#gates.length;
  }

  /** An await point for the SUT. Resolves when the scheduler opens it. */
  gate() {
    return new Promise((resolve) => this.#gates.push(resolve));
  }

  /** Drops every parked gate (their awaits never resume). */
  reset() {
    this.#gates = [];
  }

  /** Opens gates chosen by pick until done() holds. */
  async #drive(done, pick) {
    let idleSince;
    for (;;) {
      await settle();
      if (done()) return;
      if (this.#gates.length === 0) {
        idleSince ??= performance.now();
        if (performance.now() - idleSince > this.#idleTimeoutMs) {
          throw new Error(
            "deadlock: unfinished processes wait on something no gate opens",
          );
        }
        continue;
      }
      idleSince = undefined;
      const [open] = this.#gates.splice(pick(this.#gates.length), 1);
      open();
    }
  }

  /**
   * Calls fn and opens gates first-come first-served until its result
   * settles. Use it for the sequential `step` op of a gated SUT.
   */
  async complete(fn) {
    let outcome;
    Promise.resolve()
      .then(fn)
      .then(
        (value) => (outcome = { value }),
        (error) => (outcome = { error }),
      );
    await this.#drive(
      () => outcome !== undefined,
      () => 0,
    );
    if ("error" in outcome) throw outcome.error;
    return outcome.value;
  }

  /**
   * Runs the processes of a `run` request and resolves to its events.
   * call(action, process, index) performs one action on the SUT and returns
   * (or resolves to) its observation. Parked gates of an earlier run are
   * dropped first. Rejects with the first error of any process.
   */
  async run(processes, call, caseNo = 0) {
    this.reset();
    let clock = 0;
    const events = [];
    const finished = processes.map(() => false);
    let failure;
    const proc = async (p) => {
      const actions = processes[p];
      for (let i = 0; i < actions.length; i++) {
        await this.gate();
        events.push({ process: p, index: i, kind: "invoke", at: `${clock++}` });
        const result = await call(actions[i], p, i);
        let obs;
        try {
          obs = canonicalize(result);
        } catch (e) {
          throw new Error(`invalid observation: ${message(e)}`, { cause: e });
        }
        const at = `${clock++}`;
        events.push({
          process: p,
          index: i,
          kind: "return",
          at,
          observation: obs,
        });
      }
      finished[p] = true;
    };
    const start = (p) =>
      proc(p).catch((e) => {
        failure ??= new Error(`process ${p}: ${message(e)}`, { cause: e });
      });
    const stop = () => failure !== undefined;
    try {
      await this.#schedule(processes.length, start, finished, stop, caseNo);
    } finally {
      this.reset();
    }
    if (failure) throw failure;
    return events;
  }

  async #schedule(count, start, finished, stop, caseNo) {
    if (this.#mode === "serial") {
      for (let p = 0; p < count && !stop(); p++) {
        start(p);
        await this.#drive(
          () => finished[p] || stop(),
          () => 0,
        );
      }
    } else {
      const mixed =
        (Math.imul(this.#seed, 0x9e3779b1) +
          Math.imul(caseNo + 1, 0x85ebca6b)) >>>
        0;
      const next = xorshift32(mixed);
      for (let p = 0; p < count; p++) start(p);
      await this.#drive(
        () => stop() || finished.every(Boolean),
        (n) => next() % n,
      );
    }
  }
}
