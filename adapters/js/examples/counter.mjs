#!/usr/bin/env node
// Driver for crates/idealis-cli/tests/specs/stdio-driver/counter.json
// (bounded counter 0..3), in plain Node ESM.
//   idealis drive --model ../../crates/idealis-cli/tests/specs/stdio-driver/counter.json -- node examples/counter.mjs
// IDEALIS_EXAMPLE_BUG=1 makes the SUT wrong: inc from 2 does nothing.
import { asString, runDriver, vint } from "../src/index.js";

// ---- SUT (system under test) ----
class Counter {
  #n = 0;
  #bug;
  constructor(bug) {
    this.#bug = bug;
  }
  inc() {
    if (this.#n < 3 && !(this.#bug && this.#n === 2)) this.#n += 1;
    return this.#n;
  }
  dec() {
    if (this.#n > 0) this.#n -= 1;
    return this.#n;
  }
  read() {
    return this.#n;
  }
}

// ---- Driver: maps actions to SUT calls, observations to portable values ----
const bug = process.env.IDEALIS_EXAMPLE_BUG === "1";
let sut = new Counter(bug);

await runDriver({
  reset() {
    sut = new Counter(bug);
    return vint(sut.read());
  },
  step(action) {
    const name = asString(action);
    if (name !== "inc" && name !== "dec" && name !== "read") {
      throw new Error(`unknown action: ${name}`);
    }
    return vint(sut[name]());
  },
});
