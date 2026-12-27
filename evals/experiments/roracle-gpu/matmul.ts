import {
  benchGroup,
  createOracleWasm,
  createSpanRecorder,
  type Gpu,
  type MeasuredCall,
  nanosecondClock,
  type OracleBenchReport,
  type Recorded,
  type TimingBasis,
} from "../../../packages/idealis/src/oracle.js";

// lib.dom.d.ts of TypeScript 7.0 has the interfaces but not these two globals.
declare const GPUBufferUsage: Readonly<
  Record<
    "STORAGE" | "COPY_SRC" | "COPY_DST" | "MAP_READ" | "QUERY_RESOLVE",
    number
  >
>;
declare const GPUMapMode: Readonly<Record<"READ", number>>;

interface Input {
  readonly [name: string]: number;
  readonly size: number;
  readonly seed: number;
}

/** Small integers keep every sum exact in f32, so the products can be compared by equality. */
const matrix = (size: number, seed: number) => {
  let state = seed;
  return Float32Array.from({ length: size * size }, () => {
    state = (state * 48271) % 2147483647;
    return state % 16;
  });
};

/** A value for each row instead of the whole product keeps the report small. */
const digest = (product: Float32Array, size: number) =>
  Array.from({ length: size }, (_, row) => {
    let sum = 0;
    for (let column = 0; column < size; column++)
      sum = (sum * 31 + (product[row * size + column] ?? 0)) % 1_000_003;
    return sum;
  });

const onCpu = ({ size, seed }: Input) => {
  const a = matrix(size, seed);
  const b = matrix(size, seed + 1);
  const product = new Float32Array(size * size);
  for (let row = 0; row < size; row++)
    for (let inner = 0; inner < size; inner++)
      for (let column = 0; column < size; column++) {
        const at = row * size + column;
        product[at] =
          (product[at] ?? 0) +
          (a[row * size + inner] ?? 0) * (b[inner * size + column] ?? 0);
      }
  return digest(product, size);
};

const shader = (transposed: boolean) => `
@group(0) @binding(0) var<storage, read> a: array<f32>;
@group(0) @binding(1) var<storage, read> b: array<f32>;
@group(0) @binding(2) var<storage, read_write> product: array<f32>;
override size: u32;
@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) at: vec3u) {
  if (at.x >= size || at.y >= size) { return; }
  var sum = 0.0;
  for (var inner = 0u; inner < size; inner++) {
    sum += a[at.y * size + inner] * b[${transposed ? "at.x * size + inner" : "inner * size + at.x"}];
  }
  product[at.y * size + at.x] = sum;
}`;

export const run = async (basis: TimingBasis) => {
  const adapter = await navigator.gpu?.requestAdapter();
  if (!adapter) return { kind: "unavailable" as const };
  const timed = adapter.features.has("timestamp-query");
  const device = await adapter.requestDevice({
    requiredFeatures: timed ? ["timestamp-query"] : [],
  });
  let lost: string | undefined;
  void device.lost.then(({ message, reason }) => {
    lost = `device lost: ${reason} ${message}`;
  });
  const clock = nanosecondClock({
    name: "host",
    unit: "ms",
    now: () => performance.now(),
  });

  const target = (id: string, transposed: boolean) => {
    const module = device.createShaderModule({ code: shader(transposed) });
    return {
      id,
      measure: async (
        { size, seed }: Input,
        iterations: number,
      ): Promise<MeasuredCall<number[]>> => {
        const bytes = size * size * 4;
        const buffers: GPUBuffer[] = [];
        const buffer = (length: number, usage: number) => {
          const created = device.createBuffer({ size: length, usage });
          buffers.push(created);
          return created;
        };
        const queries = timed
          ? device.createQuerySet({ type: "timestamp", count: 2 })
          : undefined;
        try {
          const { STORAGE, COPY_SRC, COPY_DST, MAP_READ, QUERY_RESOLVE } =
            GPUBufferUsage;
          const pipeline = await device.createComputePipelineAsync({
            layout: "auto",
            compute: { module, entryPoint: "main", constants: { size } },
          });
          const right = matrix(size, seed + 1);
          const inputs = [
            matrix(size, seed),
            transposed
              ? right.map(
                  (_, at) =>
                    right[(at % size) * size + Math.floor(at / size)] ?? 0,
                )
              : right,
          ].map((data) => {
            const input = buffer(bytes, STORAGE | COPY_DST);
            device.queue.writeBuffer(input, 0, data);
            return input;
          });
          const output = buffer(bytes, STORAGE | COPY_SRC);
          const readable = buffer(bytes, COPY_DST | MAP_READ);
          const ticks = buffer(16, QUERY_RESOLVE | COPY_SRC);
          const readableTicks = buffer(16, COPY_DST | MAP_READ);
          await device.queue.onSubmittedWorkDone();

          const spans = createSpanRecorder(clock);
          const start = clock.now();
          const product = await spans.measureAsync("total", async () => {
            spans.measure("submit", () => {
              const encoder = device.createCommandEncoder();
              const pass = encoder.beginComputePass(
                queries && {
                  timestampWrites: {
                    querySet: queries,
                    beginningOfPassWriteIndex: 0,
                    endOfPassWriteIndex: 1,
                  },
                },
              );
              pass.setPipeline(pipeline);
              pass.setBindGroup(
                0,
                device.createBindGroup({
                  layout: pipeline.getBindGroupLayout(0),
                  entries: [...inputs, output].map((resource, binding) => ({
                    binding,
                    resource: { buffer: resource },
                  })),
                }),
              );
              const groups = Math.ceil(size / 8);
              for (let iteration = 0; iteration < iterations; iteration++)
                pass.dispatchWorkgroups(groups, groups);
              pass.end();
              encoder.copyBufferToBuffer(output, 0, readable, 0, bytes);
              if (queries) {
                encoder.resolveQuerySet(queries, 0, 2, ticks, 0);
                encoder.copyBufferToBuffer(ticks, 0, readableTicks, 0, 16);
              }
              device.queue.submit([encoder.finish()]);
            });
            await spans.measureAsync("wait", () =>
              device.queue.onSubmittedWorkDone(),
            );
            return spans.measureAsync("readback", async () => {
              await readable.mapAsync(GPUMapMode.READ);
              return new Float32Array(readable.getMappedRange().slice(0));
            });
          });
          const elapsed_ns = clock.now() - start;
          const recorded = [...spans.spans];
          if (queries) {
            await readableTicks.mapAsync(GPUMapMode.READ);
            const [from = 0n, to = 0n] = new BigUint64Array(
              readableTicks.getMappedRange(),
            );
            // Metal counters were seen to jump back between calls, so each call has its own origin.
            if (to > from)
              recorded.push({
                name: "device",
                clock: "gpu",
                start_ns: 0,
                end_ns: Number(to - from),
              });
          }
          if (lost) throw new Error(lost);
          return {
            observation: { kind: "value", value: digest(product, size) },
            elapsed_ns,
            iterations,
            checked: "last",
            spans: recorded,
          };
        } finally {
          for (const created of buffers) created.destroy();
          queries?.destroy();
        }
      },
    };
  };

  const oracle = await createOracleWasm(
    await (await fetch("/roracle.wasm")).arrayBuffer(),
  );
  const report = await benchGroup(
    oracle,
    {
      group: "matmul",
      reference: {
        id: "cpu",
        run: (input: Input) => ({ kind: "value", value: onCpu(input) }),
      },
      implementations: [target("rows", false), target("transposed", true)],
      cases: [64, 256].map((size) => ({
        id: `${size}x${size}`,
        input: { size, seed: 7 },
        workload: {
          size,
          size_unit: "side",
          amount: size ** 3,
          amount_unit: "multiply-add",
        },
      })),
    },
    {
      baseline: "rows",
      scope: "dispatches in one compute pass",
      basis,
      samples: 10,
      target_sample_ns: 20_000_000,
      max_iterations: 4096,
    },
    clock,
  );
  const { vendor, architecture, isFallbackAdapter } = adapter.info;
  const gpu: Gpu = {
    adapter: [vendor, architecture].filter(Boolean).join(" ") || "undisclosed",
    backend: "webgpu",
    kind: isFallbackAdapter ? "software" : "hardware",
    timestamps: timed
      ? "timestamp-query in ns, which the browser may round"
      : "none",
  };
  const recorded: Recorded<OracleBenchReport> = {
    version: 1,
    provenance: { gpu, runtime: navigator.userAgent },
    report,
  };
  device.destroy();
  return { kind: "measured" as const, recorded };
};
