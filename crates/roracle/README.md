# roracle

Cargoの依存名とRustのimportは`roracle`。リポジトリ内の配置は`crates/roracle`。

Rustの`#[test]`から複数実装を同じオラクルへ照合し、同じ登録で速度を比較する試作ライブラリ。任意の入力型と`PartialEq`の観測型を使える。許容誤差や順序を無視した比較は、比較器として明示する。TLA+やSMTの検査器、テストランナー、外部プロセスの実行機能は内蔵しない。

## テストへの組み込み

```sh
cargo add --dev roracle@0.0.1
```

```rust
use roracle::{Observation, OracleGroup};

#[test]
fn sum_matches_formula() -> Result<(), roracle::Error> {
    let mut group = OracleGroup::new("sum");
    group
        .case("ten", 10_u64)
        .reference("formula", |input| Observation::value(input * (input + 1) / 2))
        .test_function("iterator", |input| {
            Observation::value((0..=*input).sum::<u64>())
        });
    group.check()?.assert_matched();
    Ok(())
}
```

[`#[test]`と`Result`](https://doc.rust-lang.org/reference/attributes/testing.html)を使い、入力・関数を登録する形は[CriterionのBenchmarkGroup](https://docs.rs/criterion/latest/criterion/struct.BenchmarkGroup.html)を参考にした。CriterionのAPI互換、統計検定、proc macroは提供しない。各公開report型は、保存と集計を呼び出し側で行うために公開している。

`reference`は1つの独立した基準。`Value`との等値か、`Allowed`の許容値集合への包含を調べる。対象実装は単一の`Value`を返す。`Allowed`が空なら`invalid`、対象実装が`Allowed`を返しても`invalid`になる。`unknown`・`invalid`・`error`は、両者が同じ理由でも一致にしない。複数の結果の集約優先順位は`error > mismatch > unknown > invalid > matched`。空のsuite、重複ID、不足した登録は設定エラーとして返す。

入力と観測には所有したimmutableなスナップショットを使う。型に内包された共有可変状態までは検査できない。SUTの初期化、観測の射影、実装間の表現の正規化はcallback側が担当する。callbackの`Result`は`Observation::from(result)`で実行エラーとして保存できる。panicは通常のRustテストと同じように伝播する。

## 保存と再生

`CheckReport<I, O>`は入力・reference・各実装の観測・判定を保持する。`I`と`O`がserdeに対応していればJSONなどへ保存できる。

```rust,ignore
let saved = serde_json::to_string(&group.check()?)?;
let recorded = serde_json::from_str(&saved)?;
group.replay(&recorded)?.assert_matched();
```

`check`は全caseの観測を保持する。大きな入力や出力では、下の`check_stream`を使う。

`replay`は保存入力で対象実装だけを実行し、保存referenceへ照合する。reference callbackは呼ばない。同じgroup/reference/実装IDを登録する。case未登録なら保存caseを使い、登録済みなら入力も含めて一致を要求する。保存判定は再計算し、件数やID、集約statusの不整合を拒否する。保存データの真正性、ソース・バイナリのhash、モデル版の固定はホストの責任。

## 比較器

既定の比較は`PartialEq`の完全一致。`compare_with`で規則を置き換えると、check・bench・replayが同じ規則を使う。`Unknown`・`Invalid`・`Error`と空の`Allowed`の扱いは変わらず、比較器は値どうしの比較だけを決める。`Allowed`では、許容値のどれか1つを比較器が受理すれば一致になる。

```rust,ignore
use roracle::{Comparator, FloatTolerance};

group.compare_with(Comparator::float(FloatTolerance {
    relative: 1e-12,
    ulps: 4,
    ..FloatTolerance::default()
})?);
```

| 比較器                         | 観測型             | 規則                                                                         |
| ------------------------------ | ------------------ | ---------------------------------------------------------------------------- |
| `Comparator::float` / `floats` | `f64` / `Vec<f64>` | 絶対誤差・相対誤差・ULPのどれか1つを満たせば一致。境界値を含む               |
| `Comparator::set` / `multiset` | `Vec<T: Ord>`      | 順序を無視する。`set`は重複も無視する                                        |
| `Comparator::image`            | `RgbaImage`        | 寸法の一致を要求し、比較領域・チャンネル差・外れ画素の割合・平均差で判定する |
| `Comparator::new`              | 任意               | ID・版・設定と述語を渡す                                                     |

NaNは既定で不一致、`nan_equal`でNaNどうしを一致にする。無限大は同じ符号の無限大とだけ一致する。`0.0`と`-0.0`は既定で一致し、`distinguish_zero_sign`で区別する。`f32`は`FloatTolerance::accepts_f32`を`Comparator::new`から使う。画像の外へ出る比較領域や、寸法に合わない画素数は、同じ画像どうしでも不一致にする。

比較器を使ったreportは`version`が2になり、比較器のID・版・設定を`comparator`に記録する。`replay`は同じ比較器の登録を要求し、未登録や設定違いを、実装を実行する前に拒否する。version 1の記録は完全一致で再生する。述語の中身は検査できないので、規則を変えたら版を上げる。不一致の理由は`group.explain(&failure)`で、保存した観測から計算し直せる。

## 失敗の診断

`CheckReport`・`StreamReport`・`BenchReport`・`MeasuredReport`の`failures()`は、失敗ごとにcase ID・入力・実装ID・phase・sample・iteration・status・期待値・実際の観測を返す。事前照合の後にだけ出力が変わった場合も、実際に失敗した呼び出しの観測が入る。

| phase                                             | 意味                                                         |
| ------------------------------------------------- | ------------------------------------------------------------ |
| `check`                                           | `check`・`check_stream`・`replay`の照合                      |
| `preflight` / `warmup` / `calibration` / `sample` | benchの各段階の照合                                          |
| `clock` / `iterations` / `budget`                 | 出力は一致したが、時計・周回数・予算の異常で測定が成立しない |

観測型が文字列かバイト列（`Rc`などのポインタ越しを含む）なら、`failure.difference()`が最初に異なるbyte位置、両方の長さ、前後の短い抜粋を返す。独自の型は`Locate`を実装する。`assert_matched`は先頭5件の失敗を抜粋で表示し、report全体は出力しない。CLIは`roracle --diagnose`で同じ診断をstderrへ書く。stdoutの応答は変わらない。

## 逐次照合

```rust,ignore
use roracle::{Case, Retention, StreamConfig};

let cases = (0..100_000).map(|seed| Case { id: seed.to_string(), input: generate(seed) });
let report = group.check_stream(cases, StreamConfig {
    retain: Retention::Failures(10),
    stop_after_failed_cases: None,
})?;
report.assert_matched();
```

`check_stream`はcaseを1つずつ取り出して照合し、保持しない観測をその場で破棄する。`retain`は保持するcase（全件・最初のN件の失敗・なし）だけを決め、実行は止めない。止めるのは`stop_after_failed_cases`で、未実行のcaseが残れば`stopped`がtrueになる。statusと件数は、保持しなかったcaseも含めて集約する。空の入力と重複IDはエラーにする。重複の検査のため、IDは最後まで保持する。

`StreamReport`はreplay用の記録ではない。全件を実行して保持した場合だけ、`into_check_report`で`CheckReport`へ変換できる。

[retention.rs](examples/retention.rs)で、1 MiBの入力を200件照合したときのheapのピークと時間を測れる。

## 比較ベンチマーク

```rust,ignore
use roracle::BenchConfig;

let report = group.bench(BenchConfig {
    baseline: "iterator".into(),
    samples: 20,
    warmup: 3,
    iterations: 10,
    ..BenchConfig::default()
})?;
report.assert_matched();
```

正しさのreferenceと、速度比のbaselineは別に指定する。referenceはpreflightでcaseごとに1回実行し、計測しない。対象実装のpreflightが一致した場合だけwarmupと測定へ進む。全呼び出しの出力を、時計を止めた後に保存referenceへ照合する。途中で不一致や未確定結果が出れば、全caseの速度比を取り消し、部分sampleと失敗箇所を返す。

測るのはcallback呼び出しと出力構築。入力登録・出力の比較・破棄は時計の外に置く。SUT初期化をcallback内で行えば、その費用も含む。[Criterionのtiming loop](https://bheisler.github.io/criterion.rs/book/user_guide/timing_loops.html)とは計測境界が異なるため、比較時は`scope`へ条件を記録する。

sampleごとに開始実装を回し、隣のsampleで順序を逆にする。reportには実行順と、固定iterationsの合計nsを保存する。mean/median/min/maxは1呼び出し当たりのns。速度比は`baselineのmedian / 対象のmedian`で、対象が速いほど1を超える。信頼区間は`paired`で別に求める。`max_evaluations`はreference・preflight・warmupを含む予定呼び出し数の上限で、壁時計のtimeoutではない。

nativeの`bench`は`Instant`を使う。Wasmは`bench_with_clock(config, clock)`へ単調増加するns時計を渡す。0時間・逆行・累積時間overflowは`unknown`にし、速度比を返さない。JSON ABIは観測batchの照合を扱う。実行例は[comparison.rs](examples/comparison.rs)、外部実装比較は[評価アダプタ](../../evals/experiments/oracle-comparison)を参照。

### 実装が測った時間を使う

静的ライブラリやGPUのように実装の内部で時間を測る場合は、`measured_function`で登録する。callbackは要求された周回数を受け取り、観測・総経過ns・実行した周回数・どの周の出力を返したかを`Measured`で返す。

```rust,ignore
use roracle::{CheckedOutput, Measured, MeasuredConfig, TimingBasis};

group.measured_function("native", |input, iterations| {
    let (output, elapsed_ns) = run_native(input, iterations);
    Measured::new(Observation::value(output), elapsed_ns, iterations.into(), CheckedOutput::Last)
});
let report = group.bench_measured(MeasuredConfig {
    baseline: "native".into(),
    basis: TimingBasis::Kernel,
    ..MeasuredConfig::default()
})?;
```

`bench_measured`は、1回の呼び出しが`target_sample_ns`に届くまで実装ごとに周回数を増やし、`max_iterations`で止める。reportには較正と各sampleの総ns・周回数・照合した出力をそのまま残し、1周当たりの値は集計時に割って求める。整数へ丸めないので、平均1 ns未満も区別できる。

`TimingBasis::Kernel`は実装が返した時間、`Call`はホストの時計で測った呼び出し全体を比べる。どちらでも両方の値を記録する。`Kernel`では全実装に`measured_function`を要求する。`Call`では`test_function`も使え、時計を1周ごとに読む。

不一致のほか、sample全体が0 ns、0周、時計の逆行、`max_evaluations`の超過では、全caseの速度比を取り消す。`max_evaluations`は実装内部の周回数も数える。実装が申告した時間・周回数・`checked`の正しさは検証しない。実行例は[measured.rs](examples/measured.rs)。

### 入力サイズ・スループット

`group.sized_case(id, input, Workload::bytes(n))`のように、caseへ論理的なサイズと処理量を付けられる。`elements`・`bytes`・`square_matrix`のほか、`Workload`を直接作れば任意の単位を使える。入力は登録時に渡すので、準備の時間は計測に入らない。

`scaling(&report.timings())`は、サイズの順に中央値・毎秒の処理量・速度比・1つ小さいサイズからの変化を返す。変化は測った2点の比で、計算量の推定ではない。処理量0のスループットと、サイズ0からの変化は出さない。

### GPUと区間ごとの時間

`Measured`の`spans`へ、`submit`・`device`・`wait`・`readback`・`total`のような区間を、時計の名前と開始・終了時刻で記録できる。区間は重なってよい。`covered_ns`は同じ時計の区間を、重なりを1回だけ数えて合計する。

`TimingBasis::Span("device".into())`は、その名前の区間だけで較正と速度比を計算する。取得できなかった区間は`spans`へ入れない。区間のないsampleは失敗になり、CPU側の時間では代用しない。デバイスの喪失は`Observation::Error`で返す。WebGPUの例は[roracle-gpu](../../evals/experiments/roracle-gpu/README.md)。

## 統計と回帰検出

`report.timings()`は、`BenchReport`と`MeasuredReport`を観測を含まない共通の形へ変換する。

`paired(&rounds, case, target, &config)`は、同じround・同じsampleで測ったbaselineと対象の比を集める。中央値、中央絶対偏差（MAD、正規分布の係数は掛けない）、どちらを先に実行したかで分けた中央値を返す。照合に失敗したround、条件や入力が違うround、片方の時間がないsampleは除き、除いた理由と件数を残す。

区間は中央値のpercentile bootstrapで求める。1回の再標本化で、roundを復元抽出し、選んだ各roundの中でpairを復元抽出する。seedが同じなら結果も同じになる。pairが`min_pairs`（既定10）より少なければ区間を出さない。roundが少ないと、round間のばらつきを小さく見積もる。

`compare_performance(&before, &after, &config)`は、group・case・実装IDで対応付けて1周当たりの時間を比べる。相対と絶対の両方のしきい値に達した変化だけを改善・回帰にする。sample不足やばらつきの大きい行は`undecided`、入力・計測範囲・実行環境が違う行は`incomparable`とし、理由を付ける。照合に失敗した計測は`failed`で、性能の回帰とは分ける。全実装がそろって遅くなったcaseは、速度比が変わらなくても`slower_overall`に入る。

## 実行条件の記録

`Recorded::new(provenance, report)`で、seed・生成器と入力の版・Git SHA・実装の版・compiler・build flag・OS・CPU・GPU・runtimeをreportに付けて保存する。ホストが渡した項目だけを保存し、環境変数などを自動では集めない。`Recorded::from_json`は、条件のない従来のreportも読める。

`differences`は目的ごとに必要な条件だけを比べる。`SameInputs`は入力の由来、`SamePerformance`はそれに加えて実行環境を対象にする。両方とも未記録の項目は、一致とはみなさず`unrecorded`として返す。

## 反例の保存

`FailureSignature::of(&failure)`は、実装ID・status・エラーメッセージで失敗の種類を表す。`group.reproduce(&input, &signature)`は、別の入力で同じ失敗が起きるかを調べる。別種の失敗と、referenceが値を返せない入力は区別する。メッセージに入力ごとの値が入る場合は`any_message`で緩める。

`group.capture(...)`は、縮小後の入力でreferenceを取り直し、同じ失敗を再現できたときだけ`Counterexample`にする。再現しなければ元の入力を使う。`group.replay_counterexample(&saved)`は対象の実装だけを実行するので、修正前は同じ失敗、修正後は一致になる。

生成と縮小は[`idealis-connect`](../idealis-connect/README.md#roracleと組み合わせる)の`roracle` featureを使う。

## JSとWasmから使う

npmの`@mizchi/idealis/oracle`は、JSの実装を登録して照合・計測・再生する。実装と時計はホストで動き、判定には`@mizchi/idealis/oracle.wasm`を使うので、Rust版と同じ結果になる。

```ts
import {
  benchGroup,
  createOracleWasm,
  nanosecondClock,
} from "@mizchi/idealis/oracle";

const oracle = await createOracleWasm(wasmBytes);
const clock = nanosecondClock({
  name: "host",
  unit: "ms",
  now: () => performance.now(),
});
const report = await benchGroup(oracle, group, { baseline: "current" }, clock);
```

- 実装には`run`（観測だけを返す）か`measure`（周回数と内部の経過時間も返す）を登録する。どちらも非同期にできる
- 時計には単位を必ず書く。reportにはナノ秒の整数で記録する
- 初期化・境界コピー・処理本体は、`createSpanRecorder`で別々の区間として記録する
- 観測と入力はJSONとして複製するので、実装が出力の領域を使い回しても記録は変わらない。NaNや`undefined`はエラーになる
- 0 nsや逆行した時計は`unknown`になり、速度比を出さない。`performance.now()`の刻みは環境によって粗いので、`measure`で周回をまとめて測る

`checkGroup`は照合だけ、`replayGroup`は保存したreferenceに対する再実行を行う。reportはRust版と同じ形式で、`roracle-cli`でも表示できる。

## 対応範囲

[`idealis-connect`](../idealis-connect)は有限生成器・feedback・縮小を管理する。このcrateは固定入力に対する実装登録・照合・測定・reportを担当する。生成したcaseを`case`へ登録して併用できる。自動PBT、縮小、並列実行、プロセス隔離、任意言語のbindingはこのcrateには含まない。外部プロセスとreportの表示は[`roracle-cli`](../roracle-cli)、C ABIは[`roracle-ffi`](../roracle-ffi)、JSとWasmは`@mizchi/idealis/oracle`が担当する。[対応チェックリスト](SUPPORT.md)を参照。

## 観測batchのJSON境界

`dispatch(&[u8])`はJSON Valueを、`dispatch_json(&[u8])`はUTF-8のJSON bytesを返す。bytes APIは中間Valueを作らずに全reportをserializeする。JSONの内容は同じで、objectのkey順は保証しない。native JSONL executable `roracle`は、ホストが収集済みの観測を同じOracleGroupへ通す。version 1の入力例は[observations.rs](examples/observations.rs)を参照。`group`・`reference`・`implementations`、caseごとの`id`・`input`・`reference`・実装順の`actual`を渡す。出力は`{kind:"checked", report}`または`{kind:"error", message}`。不正な入力をmatchedのreportにしない。

入力は16 MiB、4096 cases、256 implementationsまで。caseと実装は空にできず、IDの重複と観測数のずれを拒否する。JSONの構文と入れ子の制限もserde_jsonに従う。観測は`kind`とvariantに必要なfieldだけを受理する。公開Observationのserdeと同じ`[kind, payload]`形式も受理する。wire専用visitorでpayloadを一度だけ読み、公開ObservationのDeserialize実装は変えない。不正なvariantに対するmessageの詳細は旧版と変わる場合がある。この境界は収集済み観測の照合であり、実装関数の実行や計測は行わない。

Wasmは`oracle_abi_version`、`oracle_input_resize`、`oracle_dispatch`、`oracle_output_ptr/len`とmemoryをexportする。inputへUTF-8 JSONを書き、dispatch後にoutputをコピーする。過大なresizeは0を返して前のinputを消す。bufferは次のresize/dispatchで無効になり、runtimeへの呼び出しは直列にする。JSからは上記の`@mizchi/idealis/oracle`を使う。

`dispatch_value(serde_json::Value)`も同じRequestとOracleGroupを使う。文字列を返すホストは `dispatch_value_to_json` を使うと、検査済みの応答を直接 JSON に書き出せる。どちらもcanonical serializationで16 MiBを検査し、深すぎる入れ子は再帰的にdropせず拒否する。文字列表現や重複fieldを保持する必要がある場合はbytes APIを使う。

## RustからTS型を生成する

開発用の`typescript` featureで`typescript::definitions()`を有効にする。`just oracle-types`はrequest/reportのTS宣言を生成し、`just oracle-types-check`は保存した宣言との一致を要求する。通常のbuildではts-rsを有効にしない。serdeの未知field拒否など、実行時の制約はRust側に残る。ts-rsが出す`deny_unknown_fields`未対応の警告は、TS型だけではこの制約を表せないことを示す。

[napi-rsの実験binding](../../evals/experiments/roracle-native/README.md)も同じ生成型を参照する。bindingはこのcrateの依存に含めず、既存のWasm ABIを維持する。型生成の初回対象はroracleで、他crateの全DTOにはまだ広げていない。

## JSON境界のCriterionベンチ

`just oracle-criterion`で単独・32 cases・入れ子256要素・unknownの4入力を測る。Valueとbytesの2出力を分け、入力の構築と出力の破棄は時計の外へ置く。parse・照合・全reportの生成は時計内に含む。Criterionは開発用依存で、配布libraryの実行時依存には含まない。

変更前後は同じbenchの実行ファイルを保存し、buildやtestと同時に測定しない。[0054の比較](../../evals/iterations/0054-oracle-bench-tuning.md)と[workspace手順](../../evals/experiments/workspace-oracle/README.md)を参照。

[0055の比較](../../evals/iterations/0055-oracle-hotspots.md)は、JSON観測の読み直しとJS snapshotの中間配列を減らした結果を記録する。native/Wasmの境界、Nodeの全照合、IPC込みの往復は別々に測る。
