# 0183: util/orderingの全順序を、SATで1本の鎖に固定する

issue #206。upstreamの`examples/algorithms/opt_spantree`と`book/chapter2/addressBook3d`は、予算5,000,000 workを使い切って`unknown`になる。どちらも`util/ordering`を開く。基準（baseline）は、この枝の起点のmainの先頭。commitのhashは記録（iteration）に書く。

## 観測（probe。採否の証拠にしない）

e9a071e81の木で、一時的なdriver（commitしない）を使い、予算100,000,000で解いた。

| command            |                   work | CDCLの衝突 |
| ------------------ | ---------------------: | ---------: |
| `opt_spantree` #1  |             10,335,355 |     18,035 |
| `opt_spantree` #2  |             11,868,644 |     15,624 |
| `addressBook3d` #4 | 100,000,000で`unknown` |    161,601 |

ralloyは`util/ordering`の`pred/totalOrder[elem, First, Next]`を、任意の全順序を許す制約（`^Next`の閉包を含む）に展開する。SATは、elemのatomの並べ方すべての中を探す。

Alloy 6.2.0の同梱jarを、javapで逆アセンブルして読んだ。

- `TranslateAlloyToKodkod`は、`pred/totalOrder`の3つの引数がどれもKodkodのrelationなら、Kodkodの全順序の述語（`Relation.totalOrder`）にする。そうでなければ、同じ意味の式に展開する。
- Kodkodの`SymmetryBreaker.breakTotalOrder`は、次のすべてが成り立つときに順序を固定する。
  - 順序づける集合の上限が、1つの対称な区画である（`symmetricColumnPartitions`）。
  - firstの上限が区画の最小のatomを、lastの上限が最大のatomを含む。
  - nextの下限が番号順の鎖に含まれ、nextの上限が鎖を含む。
- 固定するときは、`removePartition`でその区画をlex-leaderの対象から外す。そのうえで`boundExactly`で、firstを最小のatom、lastを最大のatom、順序づける集合をその上限、nextを鎖に固定する。

順序づける集合の下限は確かめない。そのため、exactでないsigの`pred/totalOrder`では、Alloyはそのsigをscopeいっぱいのatomにする。`util/ordering`は`exactly elem`なので、この違いは出ない。

一時的な試作（環境変数で切り替え、commitしない）で、試作の条件を満たすsigについて`First`・`Next`を番号順の鎖の定数にし、そのsigを0144のlex-leaderから外した。試作の条件は、elemが最上位・静的・exact scopeで、子がないこと。

| command            |       work | 答え                                      |
| ------------------ | ---------: | ----------------------------------------- |
| `opt_spantree` #0  |     93,567 | `Instance`                                |
| `opt_spantree` #1  |    712,503 | 変わらない                                |
| `opt_spantree` #2  |    580,810 | 変わらない                                |
| `addressBook3d` #4 | 14,378,438 | `NoCounterexample`。まだ5,000,000を超える |

下の変更を実装した木でも、同じ数になった（probe）。

ほかに、この計画では変えない既存の食い違いを2つ見つけた（probe）。

- 空の全順序: `util/ordering[P]`で`for 1 but 0 P`、または自分で書いた`pred/totalOrder`のexactly 0のsig。Alloyは解なし、ralloyは解ありになる。Kodkodの全順序の述語は`one first`を含むが、ralloyの展開は空の順序を許す。
- exactでないsigの、自分で書いた`pred/totalOrder`（`one sig`のfieldで書いたもの）: Alloyはsigをscopeいっぱいにする（`#Q = 2`がscope 3で解なし）。ralloyは式の意味どおりに解く。

## 変更

- parser: `signature fact`のうち、次の両方を満たすものを`Module::total_orders`に`(elem, first, next)`として記録する。
  - 本体がちょうど`pred/totalOrder[elem, first, next]`である。同じ名前から作った展開と構造が等しいかで判定する。
  - ownerが静的で最上位の`one sig`で、`first`（列`elem`）と`next`（列`elem, elem`）がそのownerの静的なfieldである。

  この形のfactは、解のどれでも成り立つ。`util/ordering`の`Ord`はこの形で、`util/ordering`の原本が変わっていても、この形でなければ記録しない。

- SAT: 記録した順序のうち、次のすべてを満たすものの`first`をelemの最小のatom、`next`をatomの番号順の鎖に固定する。入力の変数は作らず、定数にする。
  - elemが最上位のsigで、`var`でなく、exact scopeを持つ（そのsigのatomがすべて定まっている）。
  - ほかのsigの親（`extends`・`in`）でない。
  - ownerのatomが1つに定まっている。
  - 同じsigの順序をまだ固定していない（同じsigの2つ目以降の順序は固定しない）。
- 固定したsigは、0144のlex-leaderの対象から外す。
- `pred/totalOrder`の展開した制約は残す（固定した値で成り立つ）。列挙、インスタンスの検査（SATが返すinstanceを元の制約で検査し直す）、workの数え方は変えない。

健全性: 式はatomをsigとfieldを通してしか見ないので、最上位のsigのatomの置換は解を解へ写す（0144の根拠）。全順序の解は、そのsigのatomの置換で鎖の順序に写せる。lex-leaderはほかの最上位のsigのatomだけを動かし、固定した順序を変えないので、組み合わせても各軌道に解が残る。

## 正しさ（結果を見る前に固定）

- Red: upstreamの再生で、候補の木でAlloyと一致するようになったモデルを`upstream.ratchet.json`に足す。基準の木は、その一覧で`no longer agree`として失敗する。
- 新しいoracle group `orderings`をAlloy 6.2.0（SAT4J、同じjar）で記録し、`cargo test`で再生する。`run`と`check`の両方の答えを含め、次の形を入れる。
  - 固定する形: 最上位でexactなsigの順序。順序の位置に依る性質（`first`・`last`・`next`・`lt`・`max`・`min`）。
  - 2つの別のsigの順序。
  - 固定しない形: `extends`の子の順序、`extends`の子を持つsigの順序、`in`の子を持つsigの順序、同じsigの2つ目の順序（2つが違う順序になれること）、`lone sig`の中の順序。
- `sat_agrees_with_the_enumerator_on_the_corpus`は、新しいgroupを含めて通る。
- 新しい単体テスト: 対称性を断つ制約を常に入れて（予算の段を飛ばして）、corpusの各commandのSATの答えが列挙と一致する。基準でも通ることを確かめる。
- 新しいテスト: exactでないsigの自分で書いた`pred/totalOrder`で、SATと列挙の答えが一致する（上の既存の食い違いのため、Alloyの答えとは比べない）。
- Green: 次がすべて通る。
  - `just ralloy-test`（fmt・clippy `-D warnings`・`cargo test --all-targets`）
  - `just check`
  - `just wasm-test`
  - `just ralloy-contract`
  - `just alloy-test`
  - `just support-check-staged`

  upstreamの再生でAlloyと食い違うモデルは0のまま。

- 人工故障: 次の4件を、いずれもテストが検出する。
  - 最上位でないsig（`extends`の子）の順序も固定する。
  - 同じsigの2つ目の順序も固定する。
  - 固定したsigを、lex-leaderの対象から外さない。
  - exactでないsigの順序も固定する。

## 効果（決定的なwork）

upstreamの再生（予算5,000,000 work）で、Alloyと一致するモデルが基準より増える（`opt_spantree`を予想する）。参考として、上の3つのcommandのworkを基準と並べて記録する（判定には使わない）。

## 速度（結果を見る前に固定）

- 手順は0144aと同じ。
  - `evals/experiments/ralloy-oracle/bench.ts`と`pair.ts`を使う。
  - 20 samples、warmup 1秒、measurement 2秒。
  - baseline→candidate→candidate→baselineの順に測る。
  - baselineは基準の木、candidateはこの枝の木で、それぞれbenchのbinaryをbuildして凍結する。
- 閾値は、`core`の全ケースで開発組と確認組の比がどちらも1.1以下。
- この機械は論理CPUが4つ。各runの前に1分の負荷平均が1を下回るまで待つ。4 runのどれかで1分の負荷平均の最大が3を超えたら、その組は判定に使わない。その場合だけ、測り直しを2組まで行う。

## 判定

正しさと効果を満たし、速度の閾値を満たせば`adopt`。効果がないか、閾値を超えたケースがあれば`hold`として記録し、変更を外す。
