# idealis Go adapter

Go 1.25+。同じ Rust/Wasm コアを wazero v1.12.0 で実行する。CGO、Node、Rust のインストールは実行時には不要。利用者が ABI v1 の `idealis-core.wasm` を渡す。

module は `github.com/mizchi/idealis/adapters/go`、package は `idealis`。registry 用の version tag は未作成。リポジトリでは `just go-test` でビルドと相互運用を検証する。

モデル callback と Go の実装を接続する `Core.Check`、有限モデルから実行する `Core.CheckFinite`、保存オラクルの `Core.Replay`、実行履歴 batch の `Core.CheckHistories` を提供する。縮小候補の取得と HostTape の再検証もできる。

[利用例と制約](../../docs/go-adapter.md) を参照。Go の SUT を操作する `Driver` は呼び出し元が実装する。BFS と OS 障害注入は含まない。照合の足場は下の `testkit` にある。

## testkit

`github.com/mizchi/idealis/adapters/go/testkit` は、有限モデルの artifact と Go の実装を `go test` で照合するときの共通部品。判定はすべて Wasm コアが行い、testkit は操作列の生成・Driver の作り直し・結果の整形だけを持つ。

| 部品                | API                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| ------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Core の起動         | `FindCoreWasm` / `LoadCore` / `Core(t, path)`。compile 済みの機械語は process 全体の `CompilationCache()` で共有し、`IDEALIS_WAZERO_CACHE` の dir（未設定なら `os.UserCacheDir()/idealis/wazero`、`off` で memory のみ）にも書く。2 個目以降の Core と後続の `go test` process は compile を省く。明示 path → `IDEALIS_CORE_WASM` → 作業ディレクトリの親にある idealis checkout の release build の順に探す。何も設定されておらず見つからないときだけ skip し、設定した path が無いときは失敗にする |
| artifact と fixture | `Artifact(t, dir, name)` は `<dir>/<name>.json`、`Fixture(t, dir, name, &v)` は `<dir>/<name>.fixture.json`                                                                                                                                                                                                                                                                                                                                                                                         |
| グラフと経路        | `ParseGraph` は `modelt.finite-model` v1 だけを受ける。`EdgeCoverPaths` は到達可能な遷移ごとに「初期状態からの最短の操作列 + その遷移」を 1 本返す。`RandomWalks` は seed つきの一様ランダムウォーク                                                                                                                                                                                                                                                                                                |
| 照合                | `NewSuite(t, core, artifact)` が model を 1 回だけ索引化する。`CheckEdges` / `RandomWalks` / `CheckPaths` は経路ごとに新しい Driver で流し、`Report` に mismatch と invalid を分けて返す。`FormatMismatch` は操作列・期待・実測を出す。`RequireMatched` は mismatch と「1 本も成立しなかった」を失敗にする                                                                                                                                                                                          |
| seed                | `Seeds(t, n)`。`PROPERTY_SEEDS` で本数を変える。seed 列は固定なので本数を増やしても既定の seed は変わらない                                                                                                                                                                                                                                                                                                                                                                                         |
| property            | `RequireCLI(t, path)` で idealis-cli を起動し、`cli.Property(ctx, suite, newDriver, opts)`。生成と縮小は idealis-cli が行う。明示 path → `IDEALIS_CLI` → checkout の release build。`FormatCounterexample` で縮小済みの反例を出し、`suite.Check(ctx, driver, cx.Values())` で再生する                                                                                                                                                                                                               |
| 並行履歴            | `suite.NewHistory(initial)` の `Invoke` / `Return` / `Fail` / `Unknown` / `Cancel` で `modelt.concurrent-history` v1 を記録し、`suite.CheckHistory` でコアに linearizability を判定させる                                                                                                                                                                                                                                                                                                           |
| 協調スケジューラ    | `NewScheduler`、`Go(actor, body)`、`Run(pick)`。`PickFirst` / `PickRandom(seed)` / `PickPrefer` と、本当に並行に流す `RunFree`                                                                                                                                                                                                                                                                                                                                                                      |
| 文字列の Driver     | `StringDriver(reset, step)` は文字列の操作 → 文字列の観測の実装を `idealis.Driver` に包む                                                                                                                                                                                                                                                                                                                                                                                                           |

```go
func TestCounter(t *testing.T) {
    core := testkit.Core(t, "")
    suite := testkit.NewSuite(t, core, testkit.Artifact(t, "artifacts", "counter"))
    report, err := suite.CheckEdges(context.Background(), newDriver, 0)
    if err != nil { t.Fatal(err) }
    testkit.RequireMatched(t, report)
}
```

### 速く回す

- `NewSuite` を 1 回作り、その `CheckPaths` / `CheckEdges` / `RandomWalks` に全経路を渡す。経路ごとに `LoadModel` や `CheckFinite` をやり直すと、256 状態のモデルで 6〜27 倍遅くなる。
- Core は 1 操作ずつなので、並列の test では test ごとに `testkit.Core(t, "")` を作る。compile は cache で共有されるため、2 個目以降は instantiate だけ（約 33 ms、`-race` 約 340 ms）。
- `-race` では compile が約 17 秒かかるが、cache の dir があれば 2 回目以降の process は約 0.4 秒で読み込む。CI では dir を cache の対象にする。

### 結果の読み方

- `invalid` は「観測に対して、次の操作がどの候補状態でも不可能」になった経路。非決定的な遷移の先を経路生成が推測して外れたときに出る。matched にも mismatch にも数えない。
- `CheckHistory` の `inconclusive` は node 予算切れで、合格ではない。`unknown` / `cancel` は効果が未確定、`fail` は効果なしとして扱われる。
- `Invoke` は操作を呼ぶ直前、終わりの記録は戻った直後に置く。区間を実際より狭めると、実装の誤りでない `not-linearizable` が出る。

### 協調スケジューラの約束

actor ごとに goroutine を立てるが、同時に走るのは 1 actor だけで、actor が `yield(label)` を呼んだ点でだけ切り替わる。次に走らせる actor は `Pick` が決めるので、seed から同じ interleaving を再現できる。

- **mutex を持ったまま `yield` を呼ばない。** 次の actor がその mutex で止まり、どの actor も yield 点に戻らない。`Run` は `Timeout`（既定 30 秒）で deadlock として error を返し、止まった goroutine は回収されない。
- 実装が内部で起こす goroutine は制御しない。actor の 1 区間の中で完了を待つ。
- `yield` を actor 以外の goroutine から呼ぶと、順番の外で動いたとして error になる。

テストは `crates/idealis-cli/tests/specs/stdio-driver` の有限モデルを読み、読み出しと書き込みの間で yield する counter が `not-linearizable`、lock の外でだけ yield する counter が `linearizable` になることを確かめる。`just go-test` は idealis-cli も build し、property のテストを skip させない。
