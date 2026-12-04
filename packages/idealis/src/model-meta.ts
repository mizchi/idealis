import type { ModelMeta, ModelMetaValue } from "./contracts.js";

export type { ModelMeta, ModelMetaValue } from "./contracts.js";

export class ModelMetaError extends Error {
  override name = "ModelMetaError";
}

const checked = <M extends ModelMeta>(meta: M): M => {
  if (typeof meta.name !== "string" || meta.name === "")
    throw new ModelMetaError("Model metadata needs a non-empty string name");
  return meta;
};

/**
 * Declare static metadata next to a model:
 *
 *   export const meta = defineModelMeta({ name: "fifo-mutex", ... } as const);
 *   export const model: Model<...> = { name: meta.name, ... };
 *
 * The object must be a JSON-like literal so {@link extractModelMeta} can read
 * it from the source text without executing the module.
 */
export const defineModelMeta = <const M extends ModelMeta>(meta: M): M =>
  checked(meta);

const identifierStart = /[A-Za-z_$]/;
const identifierPart = /[\w$]/;

class Reader {
  index = 0;
  constructor(readonly source: string) {}

  fail(message: string): never {
    const line = this.source.slice(0, this.index).split("\n").length;
    throw new ModelMetaError(`${message} (line ${line})`);
  }
  peek(offset = 0): string {
    return this.source[this.index + offset] ?? "";
  }
  /** Skip whitespace and comments; report whether a newline was crossed. */
  skip(): boolean {
    let newline = false;
    while (this.index < this.source.length) {
      const char = this.peek();
      if (char === "\n") newline = true;
      if (/\s/.test(char)) this.index++;
      else if (char === "/" && this.peek(1) === "/") {
        const end = this.source.indexOf("\n", this.index);
        this.index = end === -1 ? this.source.length : end;
      } else if (char === "/" && this.peek(1) === "*") {
        const end = this.source.indexOf("*/", this.index + 2);
        if (end === -1) this.fail("Unterminated comment");
        if (this.source.slice(this.index, end).includes("\n")) newline = true;
        this.index = end + 2;
      } else break;
    }
    return newline;
  }
  word(): string {
    if (!identifierStart.test(this.peek())) return "";
    const start = this.index;
    while (identifierPart.test(this.peek())) this.index++;
    return this.source.slice(start, this.index);
  }
  expect(char: string): void {
    this.skip();
    if (this.peek() !== char) this.fail(`Expected "${char}"`);
    this.index++;
  }

  string(): string {
    const quote = this.peek();
    this.index++;
    let value = "";
    for (;;) {
      const char = this.peek();
      if (char === "") this.fail("Unterminated string");
      this.index++;
      if (char === quote) return value;
      if (quote === "`" && char === "$" && this.peek() === "{")
        this.fail("Template substitutions are not static");
      if (char === "\n" && quote !== "`") this.fail("Unterminated string");
      if (char !== "\\") {
        value += char;
        continue;
      }
      const escape = this.peek();
      this.index++;
      const simple: Record<string, string> = {
        n: "\n",
        t: "\t",
        r: "\r",
        b: "\b",
        f: "\f",
        v: "\v",
        "0": "\0",
        "\n": "",
      };
      if (escape in simple) value += simple[escape];
      else if (escape === "x" || escape === "u") {
        const braced = escape === "u" && this.peek() === "{";
        const end = braced
          ? this.source.indexOf("}", this.index)
          : this.index + (escape === "x" ? 2 : 4);
        const hex = this.source.slice(this.index + (braced ? 1 : 0), end);
        if (!/^[0-9a-fA-F]+$/.test(hex)) this.fail("Invalid escape");
        value += String.fromCodePoint(Number.parseInt(hex, 16));
        this.index = end + (braced ? 1 : 0);
      } else value += escape;
    }
  }

  value(): ModelMetaValue {
    this.skip();
    const char = this.peek();
    if (char === "{") return this.object();
    if (char === "[") {
      this.index++;
      const items: ModelMetaValue[] = [];
      for (;;) {
        this.skip();
        if (this.peek() === "]") {
          this.index++;
          return items;
        }
        if (this.peek() === ".") this.fail("Spread is not static");
        items.push(this.value());
        this.skip();
        if (this.peek() === ",") this.index++;
        else if (this.peek() !== "]") this.fail('Expected "," or "]"');
      }
    }
    if (char === '"' || char === "'" || char === "`") return this.string();
    const number = /^-?(?:\d+\.?\d*|\.\d+)(?:[eE][+-]?\d+)?/.exec(
      this.source.slice(this.index),
    );
    if (number) {
      this.index += number[0].length;
      if (identifierPart.test(this.peek())) this.fail("Unsupported number");
      return Number(number[0]);
    }
    const word = this.word();
    if (word === "true") return true;
    if (word === "false") return false;
    if (word === "null") return null;
    return this.fail(`Value is not a static literal: ${word || char}`);
  }

  object(): { [field: string]: ModelMetaValue } {
    this.index++;
    const fields: { [field: string]: ModelMetaValue } = {};
    for (;;) {
      this.skip();
      const char = this.peek();
      if (char === "}") {
        this.index++;
        return fields;
      }
      if (char === "." || char === "[")
        this.fail("Spread and computed keys are not static");
      const key = char === '"' || char === "'" ? this.string() : this.word();
      if (!key) this.fail("Expected a field name");
      if (key === "__proto__" || Object.hasOwn(fields, key))
        this.fail(`Duplicate or reserved field: ${key}`);
      this.skip();
      if (this.peek() !== ":") this.fail(`Field ${key} needs a literal value`);
      this.index++;
      fields[key] = this.value();
      this.skip();
      if (this.peek() === ",") this.index++;
      else if (this.peek() !== "}") this.fail('Expected "," or "}"');
    }
  }

  /** Skip a string, template or comment at the top level of the module. */
  skipToken(): void {
    const char = this.peek();
    if (char === '"' || char === "'") {
      this.string();
      return;
    }
    if (char === "`") {
      // Templates may hold substitutions here; skip to the closing backtick.
      this.index++;
      while (this.index < this.source.length && this.peek() !== "`")
        this.index += this.peek() === "\\" ? 2 : 1;
      this.index++;
      return;
    }
    if (identifierPart.test(char)) {
      while (identifierPart.test(this.peek())) this.index++;
      return;
    }
    this.index++;
  }

  /** `export const meta [: T] = [defineModelMeta(] {...} [as const] [satisfies T] [)]` */
  declaration(): ModelMeta {
    this.skip();
    if (this.peek() === ":") {
      let depth = 0;
      while (this.index < this.source.length) {
        const char = this.peek();
        if ("<([{".includes(char)) depth++;
        else if (
          ">)]}".includes(char) &&
          !(char === ">" && this.peek(-1) === "=")
        )
          depth--;
        else if (char === "=" && depth === 0 && this.peek(1) !== ">") break;
        this.index++;
      }
    }
    this.expect("=");
    this.skip();
    const start = this.index;
    const wrapped = this.word() === "defineModelMeta";
    if (wrapped) this.expect("(");
    else this.index = start;
    this.skip();
    if (this.peek() !== "{")
      this.fail("Model metadata must be an object literal");
    const meta = this.object();
    const suffixes = () => {
      for (;;) {
        const before = this.index;
        this.skip();
        const word = this.word();
        if (word === "as") {
          this.skip();
          if (this.word() !== "const") this.fail('Expected "as const"');
        } else if (word === "satisfies") {
          this.skip();
          if (!this.word()) this.fail("Expected a type after satisfies");
          while (this.peek() === "." || this.peek() === "<") {
            if (this.peek() === ".") {
              this.index++;
              this.word();
            } else {
              const end = this.source.indexOf(">", this.index);
              if (end === -1) this.fail("Unterminated type arguments");
              this.index = end + 1;
            }
          }
        } else {
          this.index = before;
          return;
        }
      }
    };
    suffixes();
    if (wrapped) {
      this.expect(")");
      suffixes();
    }
    const newline = this.skip();
    if (!newline && this.index < this.source.length && this.peek() !== ";")
      this.fail("Model metadata must end after its literal");
    if (typeof meta.name !== "string")
      this.fail("Model metadata needs a string name");
    return checked(meta as ModelMeta);
  }
}

/**
 * Read `export const meta = {...}` from a model module's source text without
 * executing it. Returns `undefined` when the module declares no `meta`, and
 * throws {@link ModelMetaError} when the declaration is not a static
 * JSON-like literal (computed values, spreads, substitutions) or has no name.
 * Detection is lexical: comments and string literals are skipped, regular
 * expression literals are not recognized.
 */
export const extractModelMeta = (source: string): ModelMeta | undefined => {
  const reader = new Reader(source);
  let found: ModelMeta | undefined;
  const words: string[] = [];
  while (reader.index < source.length) {
    reader.skip();
    if (reader.index >= source.length) break;
    const start = reader.index;
    const word = reader.word();
    if (!word) {
      reader.index = start;
      reader.skipToken();
      words.length = 0;
      continue;
    }
    words.push(word);
    if (words.length > 3) words.shift();
    if (words.join(" ") === "export const meta") {
      if (found) reader.fail("Duplicate model metadata");
      found = reader.declaration();
      words.length = 0;
    }
  }
  return found;
};
