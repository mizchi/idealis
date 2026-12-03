# Go からモデルと実装を照合する

`adapters/go` は Go 1.25+ の独立 module。Rust の共通 Wasm コアを [wazero](https://wazero.io/) で実行する。実行時に CGO、Node、Rust、外部プロセスを必要としない。Wasm は自動取得せず、呼び出し元が読み込み・配布する。

```sh
just go-test
```

Wasm の build、TS の相互運用 fixture 生成、CGO 無効の Go tests、race、vet、別 module の consumer を実行する。Go module の取得には最初だけ依存の download が必要。既存プロジェクトからは module path `github.com/mizchi/idealis/adapters/go` を使う。version tag は未作成なので、依存は commit に固定するか `replace` で checkout を参照する。

## 有限モデルを渡す

TS で有限グラフが閉じた場合だけ artifact を作る。この例をプロジェクト内で実行し、`toggle.json` と `just portable-build` で得た `idealis-core.wasm` を Go アプリへ渡す。

```ts
import { writeFile } from "node:fs/promises";
import { compileFiniteModel } from "@mizchi/idealis/finite";

const result = compileFiniteModel<boolean, string, boolean>(
  {
    name: "toggle",
    initial: () => [{ state: false, observation: false }],
    actions: () => ["toggle"],
    step: (state, action) =>
      action === "toggle" ? [{ state: !state, observation: !state }] : [],
    key: String,
  },
  { maxDepth: 2, maxStates: 2 },
);
if (!result.model) throw new Error(result.status);
await writeFile("toggle.json", JSON.stringify(result.model));
```

Go 側は実装への操作と観測を `Driver` に置く。モデルの遷移ロジックを実装のために呼ばない。

```go
package main

import (
    "context"
    _ "embed"
    "fmt"
    idealis "github.com/mizchi/idealis/adapters/go"
)

//go:embed idealis-core.wasm
var wasm []byte

//go:embed toggle.json
var model []byte

func main() {
    ctx := context.Background()
    core, err := idealis.New(ctx, wasm)
    if err != nil { panic(err) }
    defer core.Close(ctx)

    enabled := false
    driver := idealis.Driver{
        Reset: func(context.Context) (idealis.Value, error) {
            enabled = false
            return idealis.ValueOf(enabled)
        },
        Step: func(context.Context, idealis.Value) (idealis.Value, error) {
            enabled = !enabled
            return idealis.ValueOf(enabled)
        },
    }
    toggle, err := idealis.ValueOf("toggle")
    if err != nil { panic(err) }
    result, err := core.CheckFinite(ctx, model, driver, []idealis.Value{toggle, toggle})
    if err != nil { panic(err) }
    if result.Status != "matched" { panic(result.Status) }
    fmt.Println(result.Status)
}
```

有限モデルには TS 関数や property の式を格納しない。観測・遷移・不変条件違反のラベルを格納する。グラフが閉じていることと、全性質が安全であることは区別する。

## API と所有権

モデルの再利用は `Core.LoadModel`。戻り値の `CheckHistory` で並行・未完了の履歴、`CheckHistories` で逐次履歴 batch、`Check` で実 Driver を照合し、最後に `Close` する。保存された並行履歴は `CheckHistoryJSON` に JSON 原文を渡せる。[非同期履歴の意味](async-history.md) を参照。

| API                                                     | 用途                                                       |
| ------------------------------------------------------- | ---------------------------------------------------------- |
| `New(ctx, wasm)` / `NewWithOptions(ctx, wasm, Options)` | Core の作成。`Options.Cache` で compile 済みの機械語を共有 |
| `Check(ctx, Model, Driver, actions)`                    | Go のモデル callback と実装を照合                          |
| `CheckFinite(ctx, modelJSON, Driver, actions)`          | 共通有限モデルを使い Go の実装を照合                       |
| `Replay(ctx, Trace, Driver)`                            | 保存オラクルに対して実装を実行                             |
| `CheckHistories(ctx, modelJSON, traces)`                | 実観測の履歴 batch をモデルと照合                          |
| `Canonicalize(ctx, Value)`                              | 共通の値の検証・正規化                                     |
| `DeletionCandidates(ctx, length)`                       | 反例を削除して縮める候補を列挙                             |
| `ReplayHost(ctx, tapeJSON)`                             | HostTape の操作・結果を再検証                              |

`Model.Initial` は `[]Transition`、`Model.Step` は候補 `[]State` と操作を受け、`[]Transition` を返す。候補は履歴の観測で絞り込まれる。`State.Key` は将来の振る舞いを識別できる値にする。観測と callback の引数は immutable な snapshot として扱う。

`Result.Status` は `matched`、`mismatch`、`invalid`。実行不能な操作では `Driver.Step` を呼ばず `invalid` にする。空の初期候補でも `Driver.Reset` の観測を記録して `invalid` にする。`CheckHistories` は SUT を実行しないので、実装で反例を再現するには `Replay` または `CheckFinite` を使う。

`Value` は `json.RawMessage` の alias で、tagged JSON を保持する。`ValueOf` は整数・bool・Unicode string・bytes・list・string-keyed map を変換する。整数は十進文字列で保存し、Go の整数精度を保つ。float と struct の暗黙変換は拒否する。set / map は [portable value の wire format](portable-core.md#値とトレース) で渡し、共通コアで正規化する。生の JSON を通常の `map[string]any` に decode して Go の float64 へ落とさない。

`Driver.Dispose` は optional。受け付けた照合ごとに成功・error・panic を含め1回実行する。error または panic 時は pending session を cancel し、panic は呼び出し元へ伝える。cleanup には cancellation を外した context を渡し、複数の error は `errors.Join` で保持する。callback は渡された context を尊重する必要があり、SDK は callback の goroutine を強制停止しない。Wasm 呼び出し中の cancel は instance を閉じるため、その場合は新しい Core を作る。

## 起動と照合の費用

[計測](../evals/iterations/go-core.md)では、時間のほとんどがコア側にある。内訳と対策は次のとおり。

- **起動はほぼ全部が wazero の compile。** release の core で約 1.07 秒、`-race` の build では約 17 秒。instantiate は 1 ms 未満。`NewCache()` を `NewWithOptions(ctx, wasm, Options{Cache: cache})` に渡すと、同じ process の 2 個目以降の Core は約 33 ms（`-race` 約 340 ms）になる。`NewCacheDir(dir)` は機械語を dir にも書き、次の process は約 35 ms（`-race` 約 400 ms）で読み込む。`go test` は package ごとに別 process なので、dir の cache が効く。dir は実行される機械語を含むので、build cache と同じく他者に書かせない。Options は判定に影響しない（TS fixture の全 Result を compile 直後・cache 書き込み・cache 読み込みの 3 通りで照合している）。
- **model は 1 回だけ `LoadModel` し、経路ごとに作り直さない。** 256 状態のモデルで、経路ごとの `LoadModel` や `CheckFinite`（毎回 model を索引化する）は、1 回読み込んだ handle の `Check` より 1 経路あたり 6〜27 倍遅い。負の対照のように早く mismatch で止まる経路ほど、索引化の比重が大きい。
- **残りは往復の費用。** `Check` は 1 操作ごとにコアと 1 往復する（JSON の encode / decode を含め約 9 µs）。同じ判定を native の別 process で行う試作でも、往復の費用は約 10 µs で変わらず、1 経路あたり 0.72〜1.04 倍にとどまったため、native の経路は入れていない。

1つの Core は1操作を実行する。並行・再入は `ErrBusy`、閉じた instance は error を返す。worker ごとに Core を作り、終了時に `Close` する。自動の timeout は設定しない。

Go への BFS / PBT の移植、Go の記録ホスト、OS 障害注入は含まない。`idealis` package の縮小候補は候補の列挙までで、失敗の同一性を保つ縮小ループは呼び出し元が持つ。別 package の [`testkit`](../adapters/go/README.md#testkit) は、生成と縮小を idealis-cli に任せる property 実行と、yield 点で切り替える協調スケジューラを提供する。
