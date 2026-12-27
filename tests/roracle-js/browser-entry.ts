import { runSession } from "./session.js";

export const run = async () =>
  runSession(await (await fetch("/roracle.wasm")).arrayBuffer(), {
    name: "host",
    unit: "ms",
    now: () => performance.now(),
  });
