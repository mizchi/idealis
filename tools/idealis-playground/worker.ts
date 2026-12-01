import {
  createEngine,
  runTlaModel,
  type PlaygroundRequest,
  type TlaCheckRequest,
} from "./engine.js";

const binaries = {
  "idealis-core": new URL(
    "../../crates/idealis-core/target/wasm32-unknown-unknown/release/idealis_core.wasm",
    import.meta.url,
  ),
  rtla: new URL(
    "../../crates/rtla/target/wasm32-unknown-unknown/release/rtla.wasm",
    import.meta.url,
  ),
  ralloy: new URL(
    "../../crates/ralloy/target/wasm32-unknown-unknown/release/ralloy.wasm",
    import.meta.url,
  ),
};

const isTlaCheck = (request: PlaygroundRequest): request is TlaCheckRequest =>
  request.engine === "rtla" && request.kind === "check";

self.onmessage = async ({ data }: MessageEvent<PlaygroundRequest>) => {
  try {
    const binary = isTlaCheck(data) ? "idealis-core" : data.engine;
    const response = await fetch(binaries[binary]);
    if (!response.ok)
      throw new Error(
        `Could not load ${binary} Wasm (HTTP ${response.status})`,
      );
    const bytes = new Uint8Array(await response.arrayBuffer());
    const result = isTlaCheck(data)
      ? await runTlaModel(bytes, data)
      : (await createEngine(data.engine, bytes))(data);
    self.postMessage(result);
  } catch (error) {
    self.postMessage({
      kind: "error",
      status: "error",
      output: {
        message: error instanceof Error ? error.message : String(error),
      },
    });
  }
};
