# 0144: SATに、入れ替えられるatomの対称性を断つ制約を入れる

ralloyのSATは、同じ最上位sigのatomを入れ替えただけの解を区別せずに探す。反例がないことを示すcheck（UNSAT）では、入れ替えの数だけ同じ探索を繰り返す。Alloy 6.2.0に同梱されたモデルの再生（`tests/alloy/upstream`）で予算5,000,000 workを超えて`unknown`になる7モデルは、ほとんどがこの形だった。総当たりは0083からlex-leaderで対称性を刈っているが、SATにはない。基準は18124075e（`feat/ralloy-upstream-syntax`）。

## 観測（probe。採否の証拠にしない）

`examples`の一時的なdriver（commitしない）で、予算を200,000,000 workに上げて、`unknown`の7モデルの各commandを解いた。下の「後」は、この計画の変更を入れた木での値。

| command                                  |                前 |                後 |
| ---------------------------------------- | ----------------: | ----------------: |
| `book/appendixE/p303-hotel` #0           |        61,910,456 |         1,339,172 |
| `examples/algorithms/dijkstra` #2        | 200,000,000で未決 |         3,892,097 |
| `examples/systems/lists` #1              |        49,368,787 |         2,616,596 |
| `examples/algorithms/opt_spantree` #1    | 200,000,000で未決 |       103,692,296 |
| `book/chapter6/memory/checkFixedSize` #2 |        32,552,256 |        18,518,760 |
| `examples/toys/numbering` #0             |        14,944,835 |         8,126,516 |
| `book/chapter2/addressBook3d` #4         | 200,000,000で未決 | 200,000,000で未決 |

## 変更

`sat::Translator::declarations`に、lex-leaderの対称性を断つ制約を足す。式がatomを見るのはsigとfieldを通してだけなので、同じ最上位sigの2つのatomを入れ替えると、解は解に写る。最上位sigのatomの隣り合う組ごとに、すべての変数（sigの所属、各状態のfieldのtuple）を一つの決まった順に並べ、その並びが入れ替えた後の並び以下であることを求める。各軌道の辞書順で最小の解は残るので、答えは変わらない。比較はKodkodの既定と同じ20個の位置で打ち切る（打ち切りは制約を弱めるだけ）。整数のatomは入れ替えない。宣言の制約に入れるので、checkの反例の探索と、factの充足の確認（`NoCounterexample`と`NoInstance`の区別）の両方に効く。

## 正しさ（結果を見る前に固定）

- Red: 単体テスト「8羽の鳩を7つの巣に単射で入れるcheckを、SATが2,000,000 work以内に`NoCounterexample`と決める」。基準の実装ではこの予算で`unknown`になることを確かめた。
- Green: このテストが通る。`cargo test`（oracleの再生、upstreamの再生とratchetを含む）・clippy（`-D warnings`）・`just check`・`just wasm-test`・`just support-check`・`just alloy-test`・`just idealis-check-test`が通る。upstreamの再生でAlloyと食い違うモデルは0のまま。
- 人工故障: 次の2件を、どちらもテストが検出する。
  - 別の最上位sigのatomどうしを入れ替える組を足す。
  - 整数のatomを1つのブロックとして入れ替える。

## 速度（結果を見る前に固定）

- 手順は0143と同じ。`evals/experiments/ralloy-oracle/bench.ts`と`pair.ts`、20 samples、warmup 1秒、measurement 2秒、baseline→candidate→candidate→baselineの順。baselineは18124075eの木、candidateはこの枝の木で、それぞれbenchのbinaryをbuildして凍結する。
- 閾値は、`core`の全ケースで開発組と確認組の比がどちらも1.1以下。`core`のモデルは小さく、制約を作る費用が解く費用を上回りうるので、悪化しないことを確かめる。
- 負荷の扱いも0143と同じ。4 runのどれかで1分の負荷平均の最大が8を超えたら、その組は判定に使わない。測り直しは2組まで。
- 効果は決定的なworkで測る。upstreamの再生（予算5,000,000 work）でAlloyと一致するモデルの数が、基準の36より増える。
- `core`の閾値を超えたケースがあれば、`hold`として記録して変更を外す。
