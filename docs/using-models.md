# 有限モデル・縮小・ホスト

公開前は `just package` で作った `.tgz` を consumer に `pnpm add /path/to/mizchi-idealis-0.0.1.tgz` で導入する。Node 24+ を使う。コア利用だけならソルバーは不要。PBT は `fast-check`、TLA+ は `tla-ts`、SMT は `z3-solver` を別途導入する。ブラウザの TLA+ 用 alias には `fflate` も必要。

## モデルを artifact にする

```ts
import { writeFile } from "node:fs/promises";
import type { Model } from "@mizchi/idealis";
import { compileFiniteModel } from "@mizchi/idealis/finite";

const model: Model<number, "tick", number> = {
  name: "one-shot",
  initial: () => [{ state: 0, observation: 0 }],
  actions: (state) => (state === 0 ? ["tick"] : []),
  step: (state) => (state === 0 ? [{ state: 1, observation: 1 }] : []),
  key: String,
  invariants: [{ name: "at-most-one", check: (state) => state <= 1 }],
};
const compiled = compileFiniteModel(model, { maxDepth: 4, maxStates: 10 });
if (!compiled.model) throw new Error(compiled.status);
await writeFile("model.json", JSON.stringify(compiled.model));
```

出力は `format: "modelt.finite-model", version: 1`。state key、初期観測、操作・target・観測を持つ edge、不変条件の違反ラベルを保存する。観測は state 固有と仮定しない。重複 key、存在しない target、未知 version をロード時に拒否する。

`compileFiniteModel().status === "complete"` は、列挙した actions に対してグラフが閉じて artifact を作れた意味。不変条件がすべて成立するという意味ではない。深さ・状態数で打ち切ると `bounded`、初期状態なしは `empty` となり、artifact を返さない。actions に列挙しない入力は、この artifact では検査できない。

不変条件の式を翻訳する機能はない。TS で各到達状態を評価した違反ラベルを保存する。artifact の不変条件検査は `checkModel(createFiniteModel(artifact), bounds)` または `idealis model model.json` で行う。これは与えた有限表とラベルに対する検査。

## artifact を小さく保存する

`stringifyFiniteModel(model, { encoding: "compact" })` は同じグラフを `version: 2` の圧縮形式で書く。操作と観測の値を `values`、違反ラベルを `labels` に 1 回だけ置き、edge は `[action, target, observation]` の index、target と初期状態は `states` の位置で表す。1 行に 1 値・1 状態を書くので、追跡した artifact の差分は変わった状態の行に留まる。

```ts
import { stringifyFiniteModel } from "@mizchi/idealis/finite";

await writeFile("model.json", stringifyFiniteModel(compiled.model, { encoding: "compact" }));
```

`parseFiniteModel`・`createFiniteModel`・`loadFiniteModel`・`checkFiniteHistories`、Rust/Wasm の `load-model` / `check-finite`、Go adapter の `LoadModel` / `CheckHistories` と testkit の `ParseGraph`、`idealis model` / `idealis check`、`idealis drive --model` は version 1 と 2 のどちらも受け、読み込み後は同じ version 1 のモデルになる。範囲外の index、tuple の長さ違い、未知の field、重複 key は拒否する。`compileFiniteModel` が返す値と `stringifyFiniteModel` の既定は version 1 のまま。version 2 を読めない古い idealis は `Unsupported finite model` で拒否する。

圧縮形式で減るのは、同じ操作・観測の繰り返しと、`JSON.stringify(model, null, 2)` の字下げ。state key は状態の同一性として残すので、key の長いモデルでは key が残りの大半を占める。追跡する artifact は compact の平文で置く。git は object を zlib で圧縮し、テキストの差分で保存するので、圧縮したファイルにすると差分保存が効かなくなる。計測は `just artifact-format-eval evals/runs/artifact-format/measure.json` と [記録](../evals/runs/artifact-format/measure.json)。

## 追跡しない artifact を zstd で保存する

git で追跡しない生成物 (照合の前に毎回 compile するもの) は、差分保存を気にせず小さくできる。`@mizchi/idealis/finite/node` は列指向に並べ替えてから zstd (既定 level 19) で圧縮する。

```ts
import { readFile, writeFile } from "node:fs/promises";
import { decodeFiniteModel, encodeFiniteModel } from "@mizchi/idealis/finite/node";

await writeFile("model.json.zst", encodeFiniteModel(compiled.model));
const model = decodeFiniteModel(await readFile("model.json.zst"));
```

列指向 (`encodeColumnarFiniteModel`、`format: "modelt.finite-model-columnar"`) は、edge ごとの `[action, target, observation]` を action・target・observation の列に分け、target を遷移元からの差分で持つ。同じ種類の値が隣り合うので、汎用の圧縮器が効きやすい。finite model の新しい version ではなく容器の中身で、読み込むと version 1 のモデルになる。

`decodeFiniteModel` は先頭のマジックバイトで zstd かを判定し、zstd・平文のどちらでも、中身が列指向・compact・expanded のどれでも読む。展開は `maxBytes` (既定 512 MiB) で止める。Node 専用 (`node:zlib`) で、Rust / Wasm / Go の読み手と `idealis` CLI は zstd を読まない。それらに渡すときは TS 側で展開してから渡す。

level 19 は圧縮に時間がかかるが (状態数 5,000・edge 34,000 で約 0.15 秒)、展開の速さは level に依らない。

## artifact の出所を記録する

artifact は追跡しない生成物にすることが多く、手元に残った artifact がどの idealis で、どのモデルから作られたかは artifact 自体からは読めない。`createFiniteProvenance` は artifact の隣に置く記録を作る。artifact の形式は変えないので、Rust / Wasm / Go の読み手には影響しない。

```ts
import { readFile, writeFile } from "node:fs/promises";
import {
  checkFiniteProvenance,
  createFiniteProvenance,
  parseFiniteProvenance,
} from "@mizchi/idealis/finite";

const bounds = { maxDepth: 4, maxStates: 10 };
const sources = { "models/one-shot.ts": await readFile("models/one-shot.ts", "utf8") };
const compiled = compileFiniteModel(model, bounds);
const provenance = await createFiniteProvenance(compiled, { bounds, sources });
await writeFile("model.provenance.json", JSON.stringify(provenance, null, 2));

// 次の build で: 作り直しが要るか
const check = await checkFiniteProvenance(
  parseFiniteProvenance(JSON.parse(await readFile("model.provenance.json", "utf8"))),
  { sources, artifact: JSON.parse(await readFile("model.json", "utf8")) },
);
if (check.status === "stale") console.log(check.reasons);
```

記録は `format: "modelt.finite-provenance", version: 1`。生成した idealis の版、artifact の SHA-256 (expanded と compact で同じ値)、状態数・edge 数・bounds、渡したソース文字列ごとの SHA-256 を持つ。`checkFiniteProvenance` は idealis の版の違い、ソースの変更・追加・削除、artifact の書き換えを**全部**列挙する (1 つ目で止めない)。`artifact` を省くとソースと版だけを比べる。

記録できるのは `complete` の compile だけ。`bounded` と `empty` は artifact を返さないので拒否する。ソースとして何を渡すかは呼び出し側が決める。モデルが import する別ファイルを渡し忘れると、その変更は検出できない。

## compile せずにモデル名を読む

モデルの隣に静的なメタデータを置くと、ファイル名とモデル名の対応表を別に持たずに済む。

```ts
import { defineModelMeta, type Model } from "@mizchi/idealis";

export const meta = defineModelMeta({
  name: "fifo-mutex",
  description: "FIFO mutex with three clients",
  clauses: ["4.2"],
} as const);
export const model: Model<State, Action, Observation> = { name: meta.name, /* ... */ };
```

```sh
idealis meta models/*.ts artifacts/*.json        # [{ "file", "via", "meta" }, ...]
idealis meta --import models/legacy.ts
```

- 静的 (`extractModelMeta(source)`・既定の `idealis meta`): モジュールを実行せず、`export const meta = {...}` の JSON に近いリテラル (文字列・数・真偽値・null・配列・object、`as const`・`satisfies`・`defineModelMeta(...)` の包み) だけを読む。計算した値、spread、`${}` のある template、shorthand、`name` の無い object は `ModelMetaError`。宣言が無ければ `undefined`。検出は字句単位で、コメントと文字列は飛ばすが、正規表現リテラルは解釈しない。依存の解決・副作用・型の除去が要らない代わりに、`meta` を書く規約が要る。
- 実行 (`idealis meta --import`): モジュールを import し、`meta` export か、唯一の Model 形の export の `name` を返す。`meta` が無い既存のモデルにも使えるが、top-level のコード・依存の import・副作用を実行する。`.ts` は Node 24 の型除去で読める構文に限る。
- artifact (`*.json`): `format` と `name` だけを見る。グラフは検査しない。

`model.name` と `meta.name` の一致は、`name: meta.name` と書くことで保つ。どちらの方法も状態空間の探索は行わない。

## TS / Rust から同じモデルを使う

```ts
import { readFile } from "node:fs/promises";
import {
  createPortableWasm,
  checkFiniteHistories,
  decodePortableTrace,
} from "@mizchi/idealis/portable";
import { parseFiniteModel } from "@mizchi/idealis/finite";

const core = await createPortableWasm(
  await readFile(new URL(import.meta.resolve("@mizchi/idealis/core.wasm"))),
);
const model = parseFiniteModel(
  JSON.parse(await readFile("model.json", "utf8")),
);
const history = decodePortableTrace(await readFile("history.json", "utf8"));
console.log(checkFiniteHistories(core, model, [history]));
```

`checkFiniteHistories` は実観測の履歴をモデルと照合する。実装を操作するには `checkFiniteConformance` に portable value を受け返す Driver を渡す。モデル遷移は Rust の内部で計算し、JS のモデル関数を呼ばない。複数履歴は1 batch にまとめられる。既存の TS モデルを直接使う `checkPortableConformance` も残る。

Rust は `FiniteModel` を deserialize / normalize し、`check_history(trace)` を呼ぶ。入力・出力は Node CLI と同じ契約で、モデル言語のランタイムを必要としない。raw JSON の接続には `Engine::dispatch(bytes)` を使える。

```sh
idealis check model.json history.json
idealis model model.json
```

終了コードは matched / complete が0、mismatch / violation が1、invalid / bounded / empty が2。schema や I/O の例外も失敗として終了する。

## 反例を縮小する

`shrinkCounterexample(actions, evaluate, { maxChecks })` へ、実装を毎回 reset してモデルと再比較する関数を渡す。evaluate は matched / invalid、または mismatch と failure signature を返す。同じ signature の失敗だけを保持し、最後にも再現を確認する。例外は伝播する。

`candidates: length => coreDeletionCandidates(core, length)` で Rust と同じ削除順序を使える。TS の標準候補と Rust native の `shrink_counterexample` も同じ順序。`minimal` は1要素を削除して同じ失敗を維持できないことだけを表し、最短の全体最適解を保証しない。budget で候補を検査し切れなければ `bounded`。

観測列だけを削除して反例を作らない。縮小するたびに SUT を実行する。別の不具合へ縮まないように signature を定義する。schedule、配信、クラッシュ等も明示的な操作に含め、モデルで無効になる候補は採用しない。

## 時計・通信・永続化を注入する

`createSimulationHost` は論理時計、seed 付き選択、並べ替え・破棄できるメッセージキュー、volatile / durable storage を提供する。I/O の入口をこれらへ委譲する Driver を書く。

```ts
import { createSimulationHost } from "@mizchi/idealis/host";
const host = createSimulationHost({ seed: 3 });
host.write("counter", 1);
host.persist();
host.write("counter", 2);
host.send("a", "b", { request: "x" });
host.advance(10);
host.crash();
host.restart();
console.log(host.read("counter")); // 1
host.finish();
const tape = host.trace();
```

`persist()` は volatile 全体の atomic snapshot。crash は volatile を消し、restart は durable を復元する。時計とネットワークキューは残る。実際のディスク durability のエミュレーションや OS の crash 注入ではない。

`choose(label, choices)`、`deliver(index)`、`drop(index)` の選択を versioned な HostTape に残す。同じプログラムへ `createSimulationHost({ replay: tape })` を注入して再実行し、最後に `finish()` する。異なる入力・出力、未消費のイベント、逸脱後の finish は拒否する。read / now は状態を変えず tape に追加しない。

Rust にも `SimulationHost` があり、同じ tape を `replay_host(tape)` で検査できる。TS/Wasm は `verifyHostTape(core, tape)` を使う。これらは記録したホスト操作の実行を検査するもので、外部 SUT を自動で再実行するものではない。SUT の再現は Driver を通して行う。記録しない OS I/O や乱数は別途制御する必要がある。

## 実証と費用

`just usable-test` は原本の async-mutex の修正前後と、共通モデル・tape の TS/Rust/Wasm 照合を検査する。`just package` の後に `just usable-eval` を実行すると、実バグの corpus、縮小、記録なしの同条件比較、package consumer の結果を新しい run に保存する。再現は `just usable-replay <run-directory>`。

性能比較では TS prepared、TS wire、Wasm wire、常駐 native JSONL を分ける。1/16/64履歴、warmup3 batch・測定9 batchで順序を反転し、すべての結果と反例を照合する。wire は転送・正規化・モデル読込を含み、native の起動は別。処理系全体の利用費用として扱い、実装言語の CPU 速度比にはしない。
