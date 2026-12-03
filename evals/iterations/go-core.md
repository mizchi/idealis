# Go adapter のコア費用と compile cache（#185）

利用側の報告では、照合時間の約 7 割が wazero 上のコアで、`-race` では 1 コアの instantiate に約 20 秒かかった。[測定前の計画](../plans/go-core.md)に従い、起動・1 往復・照合・Driver を分けて測った。結論は、起動のほぼ全部が wazero の compile で、compile cache で 1/30〜1/40 になる。照合の費用は経路ごとの model 索引化と往復に寄り、native の別 process コアは採用基準（1.5 倍）に届かなかった。

## 条件

Apple M3 Pro、Darwin 25.6.0 arm64、Go 1.26.2、wazero v1.12.0、Node v24.22.3。release の `idealis_core.wasm`（4.1 MB）と native の `idealis-core` bin（同じ `Engine::dispatch` を 1 行 1 request で呼ぶ）を使った。build・test と並走させずに測った。保存 run は `evals/runs/go-core/measurement-01`。計画の条件から変えたものはない。harness の動作確認に 1 sample の試走を 1 回行い、出力は見ずに捨てた。

負荷は、stdio Driver の spec にある 4 状態の counter（edge-cover 10 本、seed 1 のランダムウォーク 200 本・4,823 操作）と、実験が生成する 256 状態の counter（ランダムウォーク 200 本・11,261 操作）、その経路で dec を無視する壊れた実装（負の対照、200 本すべて mismatch）。Driver は Go の counter 実装で、callback の中の時間は別に積算した。

## 起動（別 process、中央値、ms）

| build   | cache なし | 空の dir（初回） | 書き込み済みの dir | 同じ process の 2 個目（memory cache） |
| ------- | ---------: | ---------------: | -----------------: | -------------------------------------: |
| 通常    |    1,069.2 |          1,042.7 |               34.6 |                                   32.8 |
| `-race` |   17,019.3 |         17,174.3 |              398.1 |                                  338.2 |

compile が全体のほぼすべてで、runtime の作成と instantiate（ABI 確認を含む）は通常 0.3 ms、`-race` 1.2 ms 未満。報告の「`-race` で約 20 秒」は compile で説明できる。書き込み済み dir は cache なしの 0.032 倍（通常）/ 0.023 倍（`-race`）で、基準 1（0.5 倍以下）を満たす。

## 照合（通常 build、10 sample の中央値）

1 経路あたりの時間から Driver の時間を除いた値（µs）。比は `shared` に対するもの。

| 負荷            |  shared | reload（経路ごとに LoadModel） | finite（経路ごとに CheckFinite） |     native 試作 |
| --------------- | ------: | -----------------------------: | -------------------------------: | --------------: |
| counter 10 本   |   111.6 |                  210.9（1.89） |                    186.8（1.67） |    90.6（0.81） |
| counter 200 本  |   560.2 |                  706.3（1.26） |                    666.3（1.19） |   404.8（0.72） |
| 256 状態 200 本 | 1,374.6 |                8,414.3（6.12） |                  8,334.3（6.06） | 1,001.8（0.73） |
| 負の対照 200 本 |   311.2 |               8,506.3（27.34） |                 8,583.7（27.58） |   323.8（1.04） |

- 経路ごとの新しいコア（cache なし）は counter 10 本で 1 経路 933,769 µs、`shared` の 8,370 倍。起動の中央値は最も重い `shared` の 1 経路の 778 倍で、基準 2（10 倍以上）を満たす。
- Driver を除いたコア側の割合は `shared` で 0.965〜0.984。この Driver はほぼ費用がないので、実 SUT での割合はこれより下がる。
- 1 往復の固定費（小さな値の `canonicalize`）は Wasm 9.0 µs、native の pipe 9.8 µs。
- 往復を除いた照合（記録した trace を 1 回の `CheckHistories` にまとめる）は、native が Wasm の 0.19〜0.32 倍。Rust の照合そのものは native が 3〜5 倍速いが、効果ループでは 1 操作ごとの往復（Wasm の `shared` で 1 往復約 21 µs）が残り、全体では 0.72〜1.04 倍になる。基準 3（いずれかで 0.67 倍以下、かつ後退 10% 以内）を満たさない。
- `-race` build の `shared` は 1 経路 3,886 µs（counter 200 本）/ 7,956 µs（256 状態）で、通常の 6.9 / 5.8 倍。Go 側の encode / decode が race の計装を受ける。

全戦略（Wasm の shared / reload / finite / new-core と native 試作）の全 Result（status・checkedSteps・actual・expected・trace）の digest が、全 sample で一致した。カーネルの Wasm / native の結果も一致した。

## 採否

1. **compile cache を採用。** `idealis.NewCache` / `NewCacheDir` と `NewWithOptions(ctx, wasm, Options{Cache})` を足した。`New` の既定は変えない（cache なし、外部 process なし、CGO なし）。testkit の `LoadCore` は process 全体の `CompilationCache()` を使い、`IDEALIS_WAZERO_CACHE`（未設定なら `os.UserCacheDir()/idealis/wazero`、`off` で memory のみ）に機械語を書く。
2. **process 内の共有は「compile 済みの機械語の共有」で実現した。** 計画では 1 コアを共有する helper としたが、Core は 1 操作ずつで、並列の test で共有すると `ErrBusy` になる。memory cache があれば 2 個目の Core は 32.8 ms（`-race` 338 ms）なので、test ごとに Core を作り、compile だけを共有する形にした。`NewSuite` が 1 回だけ `LoadModel` することは既存のとおりで、経路ごとの `LoadModel` / `CheckFinite` が 6〜27 倍遅いことを README と docs に書いた。
3. **native コアは実装しない。** 往復の固定費が Wasm と同じで、照合の速さの差が効果ループで薄まる。基準を満たさない。

## adapter に入れたときに見つけた誤り

測定の bench は `CompileModule` と `InstantiateModule` を分けて呼んでいた。adapter の `New` は `Runtime.Instantiate` を使っており、wazero はこの経路の compile 済み module を instance と一緒に閉じるので、in-memory cache から消える。`-race` の test が Core ごとに約 13 秒かかったままだったことで気づいた。2 個目の Core が compile し直さないことを時間の比（3 倍の余裕）で検査する test を Red にし、cache があるときは compile と instantiate を分けて Green にした（1 個目 891 ms、2 個目 28 ms）。cache なしの `New` は従来どおり `Instantiate` を使う。

## 前後の `go test`（補助の確認）

`adapters/go` の `go test -count=1 ./...` の wall time（秒、1 回ずつ）。変更前は基点の commit `7341acc70`、変更後はこの branch。変更後は `IDEALIS_WAZERO_CACHE` に空の dir を渡した 1 回目（cold）と、同じ dir での 2 回目（warm）。adapter の test は、package 内で 1 つの `NewCache` を共有する形にも変えたので、root package の差には test の変更が含まれる。

| build   | 変更前 | 変更後 cold | 変更後 warm |
| ------- | -----: | ----------: | ----------: |
| 通常    |   29.8 |        13.1 |        22.2 |
| `-race` |  193.4 |        74.6 |        73.9 |

通常 build の cold / warm の差は package の並列実行による揺れで、cache の効果とは読まない。`-race` の root package は 190.9 → 72.7 秒で、残りは cache の test が意図して行う compile（約 17 秒 × 4）。`just go-test` 全体は 5 分 53 秒から 1 分 31 秒になった。

## 同値性

adapter の `TestTSFiniteModelsAndHostTapes` を、compile 直後のコア・cache dir に書き込むコア・別の Cache から同じ dir を読むコアの 3 通りで実行し、TS が生成した 18 件の全 Result・17 件の縮小候補・host の snapshot が一致することを確かめた。cache dir への書き込み、Core を閉じても Cache を共有する別 Core が動くこと、通常 file を dir に渡したときの拒否も test にした。

## 再生

```sh
just go-core-eval evals/runs/go-core/<new run>
just go-core-replay evals/runs/go-core/measurement-01 <new output>
```

replay は bench の source・counter の artifact・Wasm・native bin の hash を照合し（adapter の変更は note として記録し、判定の再実行で検査する）、保存した生 sample から要約を再計算し、全戦略の Result の digest を再実行で比べる。速度の再現は主張しない。`replay-01` は問題 0 件（adapter の変更 4 file を note に記録）。保存 run の sample 1 件の時間と負の対照の digest 1 件を書き換えた複製は、要約の再計算と判定の digest の両方で失敗した。

## 未解決の問い

- 往復の費用（1 操作約 21 µs のうち固定費約 9 µs）を減らすには、wire の JSON をやめるか、決定的な SUT で操作列をまとめて流して `CheckHistories` に渡す形が要る。後者は「最初の食い違いで止まる」「非決定の候補を観測で絞りながら次の操作を選ぶ」点で `Check` と同じ意味にならないので、別の API として検討する。
- native の別 process は、照合そのものが重いモデル（往復より索引化・候補の絞り込みが支配的なもの）では効く可能性がある。今回の負荷は小さな counter で、利用側の 60 モデルでの割合は測っていない。
- 利用側の「7 割」がどの内訳かは、この測定からは決められない。起動（package ごとの compile）、経路ごとの `CheckFinite`、往復のどれが効いているかを、利用側で `CompilationCache` と `NewSuite` に切り替えた前後で確かめる必要がある。
