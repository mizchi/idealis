# Go adapter のコア費用の内訳（#185）

利用側の照合で、実行時間の約 7 割が wazero 上のコアだったという報告がある。負の対照のように経路が多い照合で重く、`-race` では 1 コアの instantiate に約 20 秒かかる。何に時間を使っているかを、起動（compile / instantiate）、呼出しごとの固定費、照合そのもの、Driver（SUT）に分けて測り、安い改善から順に採否を決める。

この計画は測定の前に固定する。測定後に条件を変えた場合は、変えた条件と理由を結果に記録する。

## 対象

- コア: `crates/idealis-core/target/wasm32-unknown-unknown/release/idealis_core.wasm`（`just portable-build`）。
- native の対照: 同じ crate の `crates/idealis-core/target/release/idealis-core`。`Engine::dispatch` を 1 行 1 request の JSON で呼ぶ既存の bin で、Wasm の `modelt_dispatch` と同じ Rust の照合を使う。
- 測定は `evals/experiments/go-core/` の Go プログラムが行う。adapter の公開 API（`idealis.New` / `LoadModel` / `Check` / `CheckFinite` / `CheckHistories`）と testkit の経路生成を使う。native の試作は実験内の pipe client で、adapter の API に入れたことにはしない。
- 環境: Apple M3 Pro、darwin/arm64、Go 1.26.2、wazero v1.12.0。build・test・他の計測と並走させない。

## 負荷

| 名前            | artifact                                                             | 経路                                                | Driver                                   |
| --------------- | -------------------------------------------------------------------- | --------------------------------------------------- | ---------------------------------------- |
| `counter-edges` | `crates/idealis-cli/tests/specs/stdio-driver/counter.json`（4 状態） | testkit の edge-cover（全遷移）                     | Go の正しい counter                      |
| `counter-walks` | 同上                                                                 | testkit の RandomWalks、seed 1、200 本、長さ 16〜32 | 同上                                     |
| `ring-walks`    | 実験が生成する 0..255 の counter（256 状態、inc / dec / read）       | RandomWalks、seed 1、200 本、長さ 48〜64            | 同上（上限 255）                         |
| `ring-negative` | 同上                                                                 | `ring-walks` と同じ経路                             | dec を無視する壊れた counter（負の対照） |

Driver は Go の実装で、モデルの遷移を呼ばない。Driver の callback の中の時間は別に積算し、コア側の時間から除く。

## 測るもの

A. 起動（別 process、各 5 回。`-race` は各 3 回）

- `runtime`（`NewRuntimeWithConfig`）、`compile`（`CompileModule`）、`instantiate`（`InstantiateModule` と ABI 確認）、初回 `LoadModel` を分けて記録する。
- 構成: cache なし / 空の dir cache（初回、書き込みを含む）/ 書き込み済みの dir cache。
- build: 通常と `-race`。
- 同じ process 内で 2 個目のコアを作る費用を、in-memory cache の有無で比べる（各 5 回）。

B. 照合（通常 build、1 process、warmup 3 回のあと 10 sample、戦略の順序を sample ごとに回転）

- `shared`: 1 コア・1 回の `LoadModel` で全経路（testkit の `Suite.CheckPaths` と同じ形）。
- `reload`: 1 コアで、経路ごとに `LoadModel` / `Close`。
- `finite`: 経路ごとに `CheckFinite`（毎回 model を wire に載せる）。
- `new-core`: 経路ごとに新しいコア（`counter-edges` だけ。cache なし）。
- `native-proto`: native bin を 1 process 起動し、1 回の `load-model` で全経路（`start-loaded` / `resume` の効果ループ）。process 起動は時計の外。
- カーネル: `shared` の結果の trace を 1 回の `CheckHistories` にまとめて渡す（Wasm / native）。効果ループの往復を除いた照合の費用。
- 固定費: 小さな値の `canonicalize` を 1000 回（Wasm / native）。1 往復の費用。
- 各 sample の合計 ns、Driver の ns、往復回数を保存する。

C. `-race` build での `shared`（`counter-walks` と `ring-walks`、5 sample）。

## 同値性

- 各負荷で、全戦略（Wasm の `shared` / `reload` / `finite` / `new-core`、`native-proto`）の全 Result（status・checkedSteps・actual・expected・trace）が一致することを、計時の外で検査する。status だけでは一致としない。
- `ring-negative` は mismatch を含むこと、それ以外は全経路 matched であることを確認する。どちらかが崩れたら測定を失敗にする。
- カーネル（`CheckHistories`）の Wasm / native の結果も一致させる。

## 採否の基準（結果を見る前に固定）

1. **compile cache**: 書き込み済み dir cache の起動の中央値が cache なしの 0.5 倍以下（通常か `-race` のどちらか）なら、adapter に cache の option を足し、testkit から環境変数で使えるようにする。
2. **process 内の共有**: cache なしの起動の中央値が `shared` の 1 経路あたり中央値の 10 倍以上なら、testkit に process 全体で 1 コアを共有する helper を足し、経路ごとの `LoadModel` の作り直しを文書で避ける。`reload` / `finite` が `shared` より 1.5 倍以上遅ければ、その差も文書に書く。
3. **native コア**: `native-proto` の 1 経路あたり中央値が Wasm の `shared` の 0.67 倍以下（1.5 倍以上速い）の負荷が 1 つ以上あり、他の負荷で 10% を超える後退がない場合に限り、adapter に native の別 process 経路を opt-in で入れ、CGO なしの既定は Wasm のままにする。満たさなければ実装せず、理由を記録して未解決の問いに残す。
4. Driver を除いたコア側の割合を `shared` で報告する。速度の差に統計的な有意性は主張しない。

## 再生

`just go-core-replay <run> <out>` は、保存した source・Wasm・native bin の hash を現在のものと照合し、Go プログラムを verdict だけの mode で再実行して、保存した全 Result の digest と比べる。保存した生 sample から中央値と比を再計算し、保存した要約と一致させる。速度そのものの再現は主張しない。run は新しい directory に作り、上書きしない。
