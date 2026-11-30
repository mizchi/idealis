import { createEngine, type PlaygroundRequest } from "./engine.js";

const binaries = {
  rtla: new URL(
    "../../crates/rtla/target/wasm32-unknown-unknown/release/rtla.wasm",
    import.meta.url,
  ),
  ralloy: new URL(
    "../../crates/ralloy/target/wasm32-unknown-unknown/release/ralloy.wasm",
    import.meta.url,
  ),
};

self.onmessage = async ({ data }: MessageEvent<PlaygroundRequest>) => {
  try {
    const response = await fetch(binaries[data.engine]);
    if (!response.ok)
      throw new Error(
        `Could not load ${data.engine}.wasm (HTTP ${response.status})`,
      );
    const run = await createEngine(
      data.engine,
      new Uint8Array(await response.arrayBuffer()),
    );
    self.postMessage(run(data));
  } catch (error) {
    self.postMessage({
      status: "error",
      output: {
        message: error instanceof Error ? error.message : String(error),
      },
    });
  }
};
