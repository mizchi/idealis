# 0183: util/orderingの全順序を、SATで1本の鎖に固定する

[plan](../plans/0183-ralloy-fixed-orders.md)のとおり実装して測った。判定は`adopt`。

## 変更

- parser: `pred/totalOrder[elem, first, next]`とちょうど同じ形のsignature factを、`Module::total_orders`に`(elem, first, next)`として記録する。形は、同じ名前から作った展開と構文木が等しいかで判定する。ownerは静的で最上位の`one sig`で、`first`と`next`はその静的なfieldであること。
- SAT: 次をすべて満たす順序について、`first`をelemの最小のatomに、`next`を番号順の鎖に、定数で固定する。
  - elemが最上位・静的で、ほかのsigの親でない。
  - exact scopeで、atomのgateがすべて真である。
  - ownerのatomが1つに定まっている。
  - 同じsigの順序をまだ固定していない。

  固定したsigは0144のlex-leaderから外す。展開した制約は残し、列挙・instanceの検査・workの数え方は変えない。

## 計画の後に変わった条件

- 計画を書いたとき、基準はmainの先頭である357bb7c80（#414の途中）だった。#414と#418がmainに入ったので、計画の「この枝の起点のmainの先頭」に従い、基準は7ae6cf2ff（#418のmerge）にした。下のRed・Green・人工故障・workは、どれもこの基準とこの枝で取り直した。
- 5ac891330（#414のmerge）を起点にした最初のGreenで、upstreamの再生が`book/chapter6/hotel3`の`instance fails its own check`で失敗した。
  - 候補のSATが返す反例はRoomが3つで、`lastKey`のownerのatomごとのtuple空間が3×5×5=75になる。
  - instanceの検査は64を超える空間をresource errorにしていた（f48df76c4）。反例の答え自体はAlloyと一致する。
  - 基準のSATの反例はRoomが2つ以下で、検査できていた。
  - 検査器がそのようなfieldをtupleの集合として読むよう直す変更を、別のPR（#418）にしてmainに入れた。その後で、この計画の測定をすべて行った。#418の上で、候補のhotel3の反例は自身の検査を通る（`Mismatch`・`Property`）。
- 計画のMarkdownを`vp check --fix`で整形した（表の桁揃えと空行だけで、内容は変えていない）。

## 正しさ

- Red: 基準（7ae6cf2ff）の木に、この枝のテストだけを入れた。入れたのは`upstream.ratchet.json`、`orderings` group、`tests/alloy_oracle.rs`、`tests/semantics.rs`である。upstreamの再生は`no longer agree with Alloy: ["examples/algorithms/opt_spantree"]`で失敗した。ほかに食い違いはない。`orderings` group（7モデル・32 command）は基準でも通る。
- Green: 次がすべて通った（exit 0を確かめた）。
  - `just ralloy-test`（fmt・clippy `-D warnings`・`cargo test --all-targets`。新しい`sat_with_symmetry_breaking_agrees_with_the_enumerator_on_the_corpus`と`an_order_over_a_signature_without_an_exact_scope_stays_free`を含む）
  - `just check`
  - `just wasm-test`
  - `just ralloy-contract`
  - `just alloy-test`
  - `just support-check`
  - `just evaluate`・`just replay-evaluation`

  upstreamの再生でAlloyと食い違うモデルは0のまま。

- 人工故障（#418の上の候補の木で、`sat/mod.rs`に1件ずつ入れた）: 故障を入れない木では、oracleとupstreamの再生（12件）、`sat::tests`の2件、`semantics`の26件が通る。

  | 故障                                                                               | 結果                                                                                                                                             |
  | ---------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------ |
  | 最上位でないsig（`extends`の子）の順序も固定する（`parent.is_some()`の条件を外す） | 検出しない                                                                                                                                       |
  | 同じく、子については、atomのgateがすべて真という条件も外す                         | `orderings`の再生と、corpusの2つの差分テストが検出                                                                                               |
  | 同じsigの2つ目の順序も固定する                                                     | `orderings/second-order`の再生が検出                                                                                                             |
  | 固定したsigを、lex-leaderの対象から外さない                                        | upstreamの再生が検出（hotel1・hotel3・leader・leader_eventsの答えが変わる）。対称性を常に断つcorpusの差分テストも検出（`enums/beside-ordering`） |
  | exactでないsigの順序も固定する                                                     | `an_order_over_a_signature_without_an_exact_scope_stays_free`が検出                                                                              |

  計画は4件すべての検出を求めていた。1件目を書いたとおりに入れると、どのテストも検出しなかった。この木では、静的な`extends`の子のatomのgateは常に入力の変数なので、「atomのgateがすべて真」の条件が先に固定を止める。そのため、条件を外しても振る舞いが変わらない（等価な変異）。子についてgateの条件も外した2行目の故障は検出された。`parent.is_some()`の条件は、gateの表し方が変わったときの防御として残した。

## 効果（決定的なwork）

upstreamの再生（予算5,000,000 work）で、Alloyと一致するモデルが基準の51から52になった（`examples/algorithms/opt_spantree`）。ratchetに足した。Alloyと食い違うモデルは0のまま。

参考（予算100,000,000、判定には使わない）:

| command            |                   基準 |       候補 | 答え                     |
| ------------------ | ---------------------: | ---------: | ------------------------ |
| `opt_spantree` #0  |                206,427 |     93,567 | `Instance`               |
| `opt_spantree` #1  |             10,335,355 |    712,503 | `NoInstance`             |
| `opt_spantree` #2  |             11,868,644 |    580,810 | `NoCounterexample`       |
| `addressBook3d` #4 | 100,000,000で`unknown` | 14,378,438 | 候補は`NoCounterexample` |

`addressBook3d` #4は、まだ5,000,000を超える。

## 速度

baselineは7ae6cf2ffの木、candidateはこの枝の木（0fab354a0）で、どちらもbenchのbinaryをbuildして凍結した（sha256は各runの`manifest.json`）。4 runの前に1分の負荷平均が1を下回るのを待った。始めの負荷は0.69・0.85・0.98・0.99で、測定中の最大は0.85・0.98・0.99・1.00だった。上限3に当たらず、測り直しはしていない（[r1](../runs/0183-ralloy-r1-comparison/result.json)）。

| ケース             |     baseline |    candidate |       開発組 |       確認組 |
| ------------------ | -----------: | -----------: | -----------: | -----------: |
| `core-set-algebra` |     468.2 µs |     486.6 µs |        1.039 |        0.975 |
| `core-dense-graph` |     162.8 µs |     159.3 µs |        0.979 |        1.042 |
| `core-dag-closure` |     151.7 µs |     143.3 µs |        0.944 |        1.002 |
| ほかの10ケース     | 9.0〜79.3 µs | 8.8〜76.0 µs | 0.942〜1.030 | 0.977〜1.018 |

13ケースすべてで、両組の比が1.1以下。corpusの`core`には`util/ordering`がないので、固定は働かない。差は、順序を探す費用（factの比較と`chains`）だけである。

各runのCriterionの出力とlogは、README のとおりcommitせず、消したファイルの数・バイト数・digestを`reduced.json`に残した。

## レビュー後の変更

測定の後、PRのレビュー（CodeRabbit）を受けて、順序の候補を探す範囲を狭めた。署名factが名前を出すフィールドの組だけを試す。名前が4つを超えるfactは順序として扱わない。展開に出る名前は、要素、first、next、`totalOrder_x`の4つだけだからである。どちらの絞り込みも、展開と一致する組を除かない。認める順序は変わらない。

旧版は、`one sig`の静的フィールドの組をすべて展開して比べていた。`read_outline`が受け付ける1023フィールドのモデルでは、読むのにreleaseで3.7秒かかった。新版では4.9 msになり、`outline`の回帰テストで確かめている。`opt_spantree`のworkは上の表と同じである（93,567・712,503・580,810）。benchは測り直していない。変わったのは、factと順序の比較の回数が減ったことだけである。

## 次

- `addressBook3d` #4は14,378,438 workで、5,000,000の予算ではまだ`unknown`になる。#205の残りとして、別の計画で測る。
- 計画に書いた既存の食い違いは変えていない。空の全順序（Alloyは解なし）と、exactでないsigに自分で書いた`pred/totalOrder`（Alloyはsigをscopeいっぱいにする）である。
