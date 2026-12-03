# idealis JS adapter

Node.js 24+。依存なしの ES module。[標準入出力の Driver プロトコル](../../docs/stdio-driver.md) (version 1、`run` を含む) の Driver 側を実装する。照合・操作列の生成・縮小はホストの `idealis drive` が行い、JS 側は reset / step / run で SUT を動かして観測を返すだけ。期待値やモデルの遷移を Driver に書かない。

素の Node の ESM からも TypeScript からも使える。型は `src/index.d.ts`。TypeScript の Driver は Node 24 の type stripping でそのまま `node driver.ts` で動く (tsx でもよい)。

```js
import { asString, runDriver, vint } from "./path/to/adapters/js/src/index.js";

let counter;
await runDriver({
  reset() {
    // case の境界。SUT を完全に初期化する
    counter = new Counter();
    return vint(counter.read());
  },
  step(action) {
    const name = asString(action);
    if (name === "inc") counter.inc();
    if (name === "dec") counter.dec();
    return vint(counter.read());
  },
});
```

```sh
idealis drive --model crates/idealis-cli/tests/specs/stdio-driver/counter.json -- node adapters/js/examples/counter.mjs
```

## Driver

- `runDriver(callbacks, { input?, output? })`: 1 行 1 JSON を読み、1 行ずつ応答して EOF で resolve する (値は応答した要求の数)。既定は `process.stdin` / `process.stdout`。`bye` の後も EOF まで読み続ける。空行は無視し、行末の CR を取り除く。
- callbacks: `reset(case)` と `step(action, case, index)` が必須。`hello(model)`、`run(processes, case)`、`end(case)` は任意。どれも `Promise` を返してよい。`run` が無い Driver は `run` op に `ok: false` を返す。
- `handleLine(callbacks, line)`: 1 行を処理して応答オブジェクトを返す (空行は `undefined`)。reject しない。
- stdout はプロトコル専用。`runDriver` が `process.stdout` に書いている間、それ以外からの `process.stdout.write` (SUT の `console.log` を含む) は stderr に流す。

callback が投げた例外、callback が portable value でない値を返したこと、不正な要求・未知の op は `{"ok":false,"error":...}` (1 行のメッセージ) になる。これは**実行の失敗**で、ホストは終了コード 2 で止まる。SUT が仕様と違う値を返したことは、そのまま観測として返す。例外を観測として照合したいときは、callback 内で捕まえて `vstring("error:...")` などに写す。

## 並行実行と協調スケジューラ

JS は単一スレッドなので、`run` op ([プロトコル](../../docs/stdio-driver.md#並行実行---concurrent)) の process は OS のスレッドやプロセスではなく、同じ event loop 上の async 関数にする。`Scheduler` がその interleaving を決める。

```ts
import { runDriver, Scheduler, vint, type Value } from "./path/to/adapters/js/src/index.js";

const scheduler = new Scheduler({ seed: 1 });
// SUT は待ちの点 (ストアの読み書き、外部呼び出しの応答など) で `await scheduler.gate()` する
const perform = async (action: Value): Promise<Value> => { /* ... */ };

await runDriver({
  reset() {
    scheduler.reset();
    /* SUT を初期化 */
    return vint(0);
  },
  step: (action) => scheduler.complete(() => perform(action)),
  run: (processes, caseNo) => scheduler.run(processes, perform, caseNo),
});
```

- `scheduler.run(processes, call, caseNo)`: 全 process を async 関数として同時に始め、各 process の action を順に `call(action, process, index)` で実行して、`run` の event 列を返す。
- `scheduler.gate()`: SUT の await の点。gate で止まった process は、scheduler が開けるまで進まない。scheduler は止まっている gate から 1 つを seed つきの xorshift32 で選んで開け、microtask と `setImmediate` 1 回分を流してから次を選ぶ。各 action の invoke の前にも gate を置くので、どの action をいつ始めるかも scheduler が決める。
- 乱数の初期値は `seed` と case 番号を混ぜて作る。case ごとに別の interleaving になり、SUT の待ちがすべて gate か microtask で済むなら、履歴は (seed, case) だけで決まる。同じ seed で流せば同じ反例が出る。
- `at` は Driver 内の論理時計で、invoke と return のたびに 1 進む。invoke は `call` を呼ぶ直前、return は応答を受け取った後に刻むので、「invoke の時刻 ≤ 実際の呼び出し開始」「実際の応答 ≤ return の時刻」を満たす。
- `mode: "serial"` は process を 1 本ずつ最後まで流す。正しいモデルに対しては常に線形化可能になる対照として使う。
- `scheduler.complete(fn)`: 逐次の `step` 用。`fn` の結果が確定するまで、gate を来た順に開ける。
- gate の外の待ち (timer、実 I/O) も完了を待つが、その間に他の gate を開けることがあるので、履歴は再現しなくなる。gate が 1 つも無く、process も終わらない状態が `idleTimeoutMs` (既定 2000) 続くと deadlock として `run` を失敗させる。lock の待ちは gate ではないが、lock を持つ process の gate が開けば進むので deadlock にはならない。
- process が例外を投げると `run` は `ok: false` になる。`run` の開始時と終了時に、残った gate を捨てる (`reset()`)。

この scheduler が調べるのは「単一の event loop の中で、await の点で切り替わる interleaving」だけ。SUT が別プロセスや外部サーバーの状態を共有していて、本当に並列に動く競合を調べたいなら、gate を使わずに `run` callback で子プロセスを起動し、単調時計 (`process.hrtime.bigint()`) で invoke / return を刻む。

`examples/frequency-cap.ts` は上限 2 の frequency cap を、非同期ストア (読み書きのたびに gate) と async lock で実装する。`IDEALIS_EXAMPLE_RACE=1` で lock を外した check-then-act の競合版、`IDEALIS_EXAMPLE_SCHEDULE=serial` で直列の対照、`IDEALIS_EXAMPLE_SEED` で scheduler の seed を変える。

```sh
idealis drive --model crates/idealis-cli/tests/specs/stdio-driver/frequency-cap.json \
  --concurrent --processes 3 -- node adapters/js/examples/frequency-cap.ts
```

## 値

portable value は `{ type, value }` の frozen な plain object。生成時に検証と正規化をする。

- `vnull()` / `vbool()` / `vstring()` (Unicode scalar string のみ) / `vmodel()`
- `vint()` は safe integer の number、bigint、正規の十進文字列を受け付ける。`+1`、`-0`、`01`、小数、safe 範囲外の number は拒否する
- `vbytes(Uint8Array)` は小文字 hex にする。`vlist([...])`、`vrecord({ name: value })` か `[field, value]` の配列 (field は UTF-8 byte 順)、`vset([...])` (重複除去)、`vmap([[key, value], ...])` (重複 key を拒否)
- `canonicalize(json)` は tagged JSON を厳密に検証して正規形を返す。`decode(text)` / `encodeCanonical(value)` は JSON 文字列との変換
- `asString` / `asInt` (bigint) / `asBool` / `asBytes` / `asModelValue` は型を確かめて中身を返す
- `toNative(value)` は int を safe なら number、それ以外は bigint、bytes を `Uint8Array`、record を plain object、map を `[key, value]` の配列にする。`fromNative(x)` は null / boolean / 整数 / bigint / string / `Uint8Array` / Array / Set / Map / plain object を変換する

不正な値は `InvalidValue` を投げる。

## テスト

```sh
adapters/js/test.sh                                                    # 単体テスト (node:test) と tsc
IDEALIS_BIN=crates/idealis-cli/target/release/idealis adapters/js/test.sh  # 加えて idealis drive で検査
```

単体テストは値 (共有 fixture `fixtures/portable-values.json` を含む)、in-memory stream でのプロトコル、scheduler (seed の再現性、論理時計の順序、直列 mode、例外と deadlock) を検査する。tsc はリポジトリ直下で `pnpm install` してあれば `src/index.d.ts` と TypeScript の例を型検査する。

`IDEALIS_BIN` を渡すと、counter の正常版が edge-cover / property で終了コード 0、`IDEALIS_EXAMPLE_BUG=1` の故障版が 1、frequency cap は逐次 (edge-cover / property) では競合版も 0、`--concurrent` では正常版が 0・競合版が 1・直列 schedule の競合版が 0 (seed 1〜3)、同じ seed で流した競合版の結果 JSON が byte 単位で一致することを確認する。

frequency cap の競合版 (`--processes 3 --length 3`) を `--cases 1`、ホストの seed 1〜200 で流したときの 1 case あたりの検出率は 134/200。正しい版は 64 case × 30 seed で誤検出 0。
