/**
 * zstd containers for finite models. Node only: it uses node:zlib, so it lives
 * apart from the portable core.
 */
import { constants, zstdCompressSync, zstdDecompressSync } from "node:zlib";
import type { FiniteModel, FiniteModelArtifact } from "./contracts.js";
import {
  encodeColumnarFiniteModel,
  parseColumnarFiniteModel,
} from "./finite-columnar.js";
import { parseFiniteModel } from "./finite.js";
import { PortableCoreError } from "./portable-value.js";
import { isRecord } from "./trace.js";

const ZSTD_MAGIC = [0x28, 0xb5, 0x2f, 0xfd] as const;
const DEFAULT_LEVEL = 19;
const DEFAULT_MAX_BYTES = 512 * 1024 * 1024;

const isZstd = (bytes: Uint8Array): boolean =>
  bytes.length >= 4 && ZSTD_MAGIC.every((b, i) => bytes[i] === b);

/** Columnar layout, then zstd. Level 19 by default: decoding cost does not grow with it. */
export const encodeFiniteModel = (
  artifact: FiniteModelArtifact,
  options: { readonly level?: number } = {},
): Uint8Array =>
  new Uint8Array(
    zstdCompressSync(
      Buffer.from(JSON.stringify(encodeColumnarFiniteModel(artifact))),
      {
        params: {
          [constants.ZSTD_c_compressionLevel]: options.level ?? DEFAULT_LEVEL,
        },
      },
    ),
  );

/**
 * Read a finite model from bytes: zstd or plain, holding a columnar, compact or
 * expanded model. Inflation stops at maxBytes (512 MiB by default).
 */
export const decodeFiniteModel = (
  bytes: Uint8Array,
  options: { readonly maxBytes?: number } = {},
): FiniteModel => {
  const maxBytes = options.maxBytes ?? DEFAULT_MAX_BYTES;
  let text: Uint8Array = bytes;
  if (isZstd(bytes)) {
    try {
      text = zstdDecompressSync(bytes, { maxOutputLength: maxBytes });
    } catch (cause) {
      throw new PortableCoreError(
        "protocol",
        `Unreadable zstd finite model: ${(cause as Error).message}`,
      );
    }
  } else if (bytes.length > maxBytes)
    throw new PortableCoreError(
      "protocol",
      "Finite model exceeds the size limit",
    );
  let value: unknown;
  try {
    value = JSON.parse(new TextDecoder("utf-8", { fatal: true }).decode(text));
  } catch {
    throw new PortableCoreError("protocol", "Finite model is not UTF-8 JSON");
  }
  return isRecord(value) && value.format === "modelt.finite-model-columnar"
    ? parseColumnarFiniteModel(value)
    : parseFiniteModel(value);
};
