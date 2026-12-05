# 0144a: SATの対称性を断つ制約を、小さな予算で決まらないcommandにだけ入れる

[plan](../plans/0144a-ralloy-sat-staged-symmetry-breaking.md)のとおり、SATを2段にして測った。判定は`adopt`。

## 変更

`sat::analyze`は、まず対称性を断つ制約なしで、予算`min(100,000, 上限)`で解く。決まらなければ、0144の制約を宣言に入れて、残りの予算で解き直す。fieldのtupleの数が100,000以上のcommandは1段目を飛ばす。`Budget::tick`は、workが上限以上なら止まる（これまでは等しいときだけだった）。

## 正しさ

- Red（鳩の巣）: 「8羽の鳩を7つの巣に単射で入れるfactの下で、`#Pigeon <= #Hole`のcheckを、SATが2,000,000 work以内に`NoCounterexample`と決める」。基準は2,000,000 workで`unknown`。変更後は通る。
- Red（予算）: 計測の前の追記のとおり。人工故障の準備中に、1段目の予算を0にした木で再生が止まらなくなった。初めのworkが1段目の予算を超えていると、`tick`の上限が効かなかった。本来の100,000でも、tupleが100,000を超えるcommandで同じことが起きる。「tupleが158,720ある、予算400,000で決まらないcheckが、60秒以内に予算以下のworkで返る」テストを足した。修正前は約60秒回って、予算を超えたworkで返った。修正後は通る。
- Green: `cargo test`（oracleの再生、upstreamの再生とratchetを含む）・clippy（`-D warnings`）・`just check`・`just wasm-test`・`just support-check`・`just alloy-test`・`just idealis-check-test`が通った（どれもexit 0を確かめた）。
- 人工故障: 計画の3件はすべて検出した。
  - 1段目の予算を0にした木（全commandが2段目に回る）では、「別の最上位sigのatomどうしを入れ替える組を足す」と「整数のatomを1つのブロックとして入れ替える」の両方を、`sat::tests::sat_agrees_with_the_enumerator_on_the_corpus`が検出した。故障を入れない場合、予算0の木でもテストは全部通った。
  - 予算100,000の木では、「別の最上位sigのatomを入れ替える」はupstreamの再生がAlloyとの食い違いとして検出した。2段目に回るupstreamのモデルで答えが変わったためで、計画では「検出しない」と予想していたので、予想は外れた。「整数のatomを入れ替える」は検出されなかった（予想どおり）。
  - 「2段目に移らない」は、upstreamの一致が28に下がり、ratchetが検出した。

## 効果（決定的なwork）

upstreamの再生（予算5,000,000 work）で、Alloyと一致するモデルが36から39になった。0144と同じ3つで、`book/appendixE/p303-hotel`・`examples/algorithms/dijkstra`・`examples/systems/lists`。Alloyと食い違うモデルは0のまま。ratchetにこの3つを足した。

## 速度

baselineは508d74462。Rustのソースは0144のbaseline（18124075e）と同じなので（`crates/`のdiffが空）、0144で凍結したbinaryをそのまま使った。candidateはこの枝の木でbuildして凍結した（sha256は各runの`manifest.json`）。

- 1組目（`0144a-ralloy-baseline-development`だけ）は、計測の前に止まった。baselineのbinaryは、build時のworktreeからコーパスを読む（`CARGO_MANIFEST_DIR`）。そのworktreeが消えていた。同じpathに508d74462のworktreeを作り直した。計測値はないので、組には数えない。
- 2組目（[r2](../runs/0144a-ralloy-r2-comparison/result.json)）と3組目（[r3](../runs/0144a-ralloy-r3-comparison/result.json)）は`void`。どちらもcandidate-developmentの最中に、1分の負荷平均の最大が上限8を超えた（28.68と20.24）。負荷は、2本目の始まりから約1分かけて上がった。同じ時間に、別の作業のPlaywright（firefox・node）とウイルス対策のプロセスがCPUを使っていた。同じcandidateのbinaryを使うconfirmationのrunでは、r3の負荷は3.44以下だった。
- 4組目（[r4](../runs/0144a-ralloy-r4-comparison/result.json)、測り直しの2組目）は、4 runの負荷の最大が2.54・1.99・1.91・1.52で、上限に当たらなかった。判定はこの組で行った。r3からは、4 runそれぞれの前に、1分の負荷平均が3を下回るまで待った。判定の規則は変えていない。

| ケース             |     baseline |    candidate |       開発組 |       確認組 |
| ------------------ | -----------: | -----------: | -----------: | -----------: |
| `core-set-algebra` |     325.8 µs |     326.6 µs |        1.002 |        0.997 |
| `core-dense-graph` |     102.1 µs |     101.4 µs |        0.994 |        1.001 |
| `core-dag-closure` |      97.4 µs |      94.8 µs |        0.974 |        1.030 |
| ほかの10ケース     | 6.2〜56.6 µs | 6.0〜54.1 µs | 0.957〜1.024 | 0.991〜1.059 |

13ケースすべてで、両組の比が1.1以下。0144で悪化した`core-set-algebra`（1.672）と`core-dense-graph`（1.310）は、基準と同じ速さに戻った。どちらも1段目で決まり、制約を作らないため。

## 次

- 予算100,000の木では、整数のatomを入れ替える故障を、どのテストも検出しなかった。2段目に回るのはupstreamの重いモデルと、追加した2つのテストだけで、整数のatomの入れ替えで答えが変わるcommandはその中になかった。2段目を通り、整数を使う小さなテストを足すと、この種の故障を拾えるかもしれない。
- upstreamで`unknown`が残る4モデル（`opt_spantree`・`checkFixedSize` #2・`numbering` #0・`addressBook3d` #4）は、0144のprobeでも予算5,000,000を超えていた。制約を作る費用を下げる案（atomを含むtupleの索引）は、この4つで決定的なworkを測ってから計画にする。
