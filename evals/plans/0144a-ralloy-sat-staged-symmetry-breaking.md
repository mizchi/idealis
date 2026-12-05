# 0144a: SATの対称性を断つ制約を、小さな予算で決まらないcommandにだけ入れる

[0144](0144-ralloy-sat-symmetry-breaking.md)は`hold`だった。lex-leaderの制約は難しいcheckを大きく速くしたが、`core`の小さなケース（`core-set-algebra`・`core-dense-graph`）では制約を作る費用が解く費用を上回り、比が1.1を超えた。基準は508d74462（`feat/ralloy-upstream-syntax`、0144の変更を外した木）。

## 観測（probe。採否の証拠にしない）

`examples`の一時的なdriver（commitしない）で、oracleのコーパス（`core`・`relations`・`hierarchy`・`calls`・`integers`）の全commandを基準のSATで解いた。最も多くworkを使ったのは`core-dense-graph` #1の3,080 work。0144のprobeでは、upstreamの`unknown`だったcommandは制約なしで14,944,835 work以上を使っていた。

## 変更

`sat::analyze`を2段にする。まず制約なしで、予算`min(100,000, 上限)`で解く。決まらず、上限が残っていれば、0144の制約を宣言に入れて解き直す。2段目は、1段目で使ったworkに、fieldのtupleの数（1段目の初めにも数えたもの）をもう一度足したところから数える。上限に届けば`unknown`。100,000は、コーパスで最も多いcommandの約30倍で、測る前にこの値に固定する。制約そのものは0144と同じ（隣り合う組、20個の位置で打ち切り、整数は入れ替えない）。

計測の前の追記: fieldのtupleの数が1段目の予算以上のcommandは、1段目を飛ばす。人工故障の準備中に、1段目の予算を0にした木で再生が止まらなくなって見つけた。`Budget::tick`は`work == limit`のときしか止まらないので、初めのworkが予算を超えていると上限が効かなかった。あわせて、`tick`は`work >= limit`で止まるようにした。単体テスト「fieldのtupleが158,720ある、予算400,000で決まらないcheckが、60秒以内に予算以下のworkで返る」を足した。修正前は約60秒回って予算を超えたworkで返り、失敗することを確かめた。

## 正しさ（結果を見る前に固定）

- Red: 単体テスト「8羽の鳩を7つの巣に単射で入れるfactの下で、`#Pigeon <= #Hole`のcheckを、SATが2,000,000 work以内に`NoCounterexample`と決める」。基準の実装ではこの予算で`unknown`になることを確かめた。
- Green: このテストが通る。`cargo test`（oracleの再生、upstreamの再生とratchetを含む）・clippy（`-D warnings`）・`just check`・`just wasm-test`・`just support-check`・`just alloy-test`・`just idealis-check-test`が通る。upstreamの再生でAlloyと食い違うモデルは0のまま。
- 人工故障: 次の3件を、いずれもテストが検出する。
  - 別の最上位sigのatomどうしを入れ替える組を足す（0144と同じ）。
  - 整数のatomを1つのブロックとして入れ替える（0144と同じ）。
  - 2段目に移らず、1段目の`unknown`をそのまま返す。

人工故障の最初の2件は制約の中身を壊すもので、1段目で決まるコーパスのcommandでは効かない。検出できるかを、結果を見る前の予想として書いておく: 1段目の予算を0にして全commandを2段目に回したときにだけ、0144と同じテストが検出する。この場合は、予算を0にした木で検出を確かめる。

## 速度（結果を見る前に固定）

- 手順は0144と同じ。`evals/experiments/ralloy-oracle/bench.ts`と`pair.ts`、20 samples、warmup 1秒、measurement 2秒、baseline→candidate→candidate→baselineの順。baselineは508d74462の木、candidateはこの枝の木で、それぞれbenchのbinaryをbuildして凍結する。
- 閾値は、`core`の全ケースで開発組と確認組の比がどちらも1.1以下。
- 4 runのどれかで1分の負荷平均の最大が8を超えたら、その組は判定に使わない。測り直しは2組まで。
- 効果は決定的なworkで測る。upstreamの再生（予算5,000,000 work）でAlloyと一致するモデルの数が、基準の36より増える。
- `core`の閾値を超えたケースがあれば、`hold`として記録して変更を外す。
