#!/usr/bin/env node
// Concurrent driver for crates/idealis-cli/tests/specs/stdio-driver/frequency-cap.json
// (cap = 2), in TypeScript. Node 24 runs it directly (type stripping); tsx works too.
//   idealis drive --model ../../crates/idealis-cli/tests/specs/stdio-driver/frequency-cap.json \
//     --concurrent --processes 3 -- node examples/frequency-cap.ts
//
// The SUT keeps its count in an asynchronous store (think of a remote key-value
// store). Every store call is an await point gated by the Scheduler, so the
// interleaving of concurrent requests is chosen by the seeded scheduler instead
// of the event loop. `request` serves while the count is below the cap and then
// increments it, holding an async lock across the read and the write.
//
// env:
//   IDEALIS_EXAMPLE_RACE=1          drop the lock: check-then-act with a lost update
//   IDEALIS_EXAMPLE_SCHEDULE=serial run the processes one after another (a control)
//   IDEALIS_EXAMPLE_SEED=<n>        scheduler seed (default 1), mixed with the case number
import {
  asString,
  runDriver,
  Scheduler,
  vint,
  vstring,
  type Value,
} from "../src/index.js";

// ---- SUT (system under test) ----
class Store {
  #count = 0;
  readonly #scheduler: Scheduler;
  constructor(scheduler: Scheduler) {
    this.#scheduler = scheduler;
  }
  async get(): Promise<number> {
    await this.#scheduler.gate();
    return this.#count;
  }
  async set(n: number): Promise<void> {
    await this.#scheduler.gate();
    this.#count = n;
  }
}

/** A FIFO async mutex. */
class Lock {
  #tail: Promise<void> = Promise.resolve();
  async hold<T>(fn: () => Promise<T>): Promise<T> {
    const previous = this.#tail;
    let release = () => {};
    this.#tail = new Promise((resolve) => (release = resolve));
    await previous;
    try {
      return await fn();
    } finally {
      release();
    }
  }
}

class FrequencyCap {
  readonly #store: Store;
  readonly #lock = new Lock();
  readonly #cap: number;
  readonly #race: boolean;
  constructor(store: Store, cap: number, race: boolean) {
    this.#store = store;
    this.#cap = cap;
    this.#race = race;
  }
  #locked<T>(fn: () => Promise<T>): Promise<T> {
    return this.#race ? fn() : this.#lock.hold(fn);
  }
  request(): Promise<"served" | "rejected"> {
    return this.#locked(async () => {
      const n = await this.#store.get();
      if (n >= this.#cap) return "rejected";
      await this.#store.set(n + 1);
      return "served";
    });
  }
  read(): Promise<number> {
    return this.#locked(() => this.#store.get());
  }
}

// ---- Driver ----
const race = process.env.IDEALIS_EXAMPLE_RACE === "1";
const mode =
  process.env.IDEALIS_EXAMPLE_SCHEDULE === "serial" ? "serial" : "seeded";
const seed = Number(process.env.IDEALIS_EXAMPLE_SEED ?? "1");
const scheduler = new Scheduler({ seed, mode });
let sut = new FrequencyCap(new Store(scheduler), 2, race);

async function perform(action: Value): Promise<Value> {
  const name = asString(action);
  if (name === "request") return vstring(await sut.request());
  if (name === "read") return vint(await sut.read());
  throw new Error(`unknown action: ${name}`);
}

await runDriver({
  reset() {
    scheduler.reset();
    sut = new FrequencyCap(new Store(scheduler), 2, race);
    return vint(0);
  },
  step: (action) => scheduler.complete(() => perform(action)),
  run: (processes, caseNo) => scheduler.run(processes, perform, caseNo),
});
