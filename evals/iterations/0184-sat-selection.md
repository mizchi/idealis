# 0184: `sat` で set selection を検査し、所有権モデルの反例を出す

[plan](../plans/0184-sat-selection.md) のとおり実装して測った。判定は `partial`。壊れた検査器15構成のうち14構成で、`idealis-check --checker sat` から反例が出た。`forgetsZeroTurns` は、5手で SAT の仕事量の上限に当たった。

## 反例

run は [`0184-sat-selection-r1`](../runs/0184-sat-selection-r1/result.json)。4並行で、全体で51秒。どの反例も、参照評価器の遷移で読み戻せた。1つ少ない手数では、どれも `holds` だった。

| 構成                   | 予想した手数 | 最短の手数 | 反例                                                               | 秒（その手数） |
| ---------------------- | -----------: | ---------: | ------------------------------------------------------------------ | -------------: |
| `withoutLiveView`      |            3 |          3 | `borrow V S; write S; useView V`                                   |            0.6 |
| `withoutMutPlaceEmpty` |            2 |          2 | `take B; finish`                                                   |            0.5 |
| `withoutViewEscapes`   |            2 |          2 | `borrowInner One; useView One`                                     |            0.4 |
| `dropsElse`            |            3 |          3 | `borrowEither W; write A; useView W`                               |            0.9 |
| `overwritesOnBranch`   |            4 |          4 | `borrow One S; borrowMaybe One B; take S; useView One`             |            2.3 |
| `omitsCallWrite`       |            3 |          3 | `borrow Two B; touchB; takeKeepMaybe`                              |            0.8 |
| `rebindForgets`        |            4 |          4 | `borrow V B; rebind V One; write B; takeKeep`                      |            3.2 |
| `oneTurn`              |            4 |          4 | `enterLoop; borrowInner One; nextTurn; useView One`                |            3.8 |
| `turnLives`            |            5 |          4 | `enterLoop; borrowTurn W; nextTurn; useView W`                     |            5.0 |
| `fieldForgets`         |            3 |          2 | `borrowInner One; useView One`                                     |            0.6 |
| `keepForgets`          |            4 |          4 | `borrow One B; passKeep; write B; useView One`                     |            1.3 |
| `memory`               |            2 |          2 | `take S; borrow V S`                                               |            0.7 |
| `forgetsZeroTurns`     |            6 |          - | 4手まで `holds`（16.3秒）、5手は `unknown`（23.1秒）               |              - |
| `withoutUseAfterMove`  |            2 |          2 | `take A; borrow V A`（測る前に見た構成）                           |            0.5 |
| `omitsStore`           |            4 |          4 | `borrow V B; storeOne V; write B; useView One`（測る前に見た構成） |            1.0 |

測る前に見ていない13構成では、12構成で予想の手数以下の反例が出た。`turnLives` と `fieldForgets` では、手で書いて保存してあった反例より1手短いものが見つかった。

危険なプログラムを受理しない5構成（`blood`・`bystruct`・`fieldwise`・`withoutWholeMove`・`straight`）は、3手まですべて `holds`（2.9〜5.7秒）。

r1 のあとで、main に SAT の変数消去（[0184b](0184b-ralloy-variable-elimination-fixed-values.md)）が入った。取り込んだ版で同じ測定をやり直した（[`0184-sat-selection-r2`](../runs/0184-sat-selection-r2/result.json)、全体で101秒）。判定と手数は、20構成すべてで r1 と同じだった。上の表は r1 のもので、r2 では9構成で、同じ手数の別の反例が出た。

レビューを受けて、測定のあとで `refute` を直した。並行数を plan の4に固定し（r1・r2 は4 CPU のマシンで測ったので、同じ4並行）、run ID を計測の前に確保し、検査器とモデルを最初にコピーして、全部の問いをそのコピーに向ける。r1・r2 は直す前の実行器の記録で、測り直していない。

## `forgetsZeroTurns`

結果を見たあとで、SAT の仕事量の上限を5,000万から20億に上げて試した（判定には使わない。変数消去を取り込む前の版）。5手は157秒で `holds`、6手は500秒で終わらなかった。保存してある反例は6手なので、最短は6手である。上限を上げるだけでは届かない。

## 正しさ

- **main の誤答を1つ直した**: `choose` の中の数が、Alloy の整数の幅の計算に入っていなかった。幅を超えた数は桁あふれし、破れる不変条件に `sat` が `holds` と答えることがあった（`choose(j: C + select(k: Job | #waiting < 9))`。`reference`・`explicit`・`rprob` は `violated`）。式の種類をすべて書き出し、新しい式が黙って抜けないようにした。[回帰試験](../../crates/idealis-check/tests/sat_select.rs)の `a_number_inside_a_choice_does_not_wrap`。
- **レビューで、同じ計算の誤りがさらに2つ見つかった**。CodeRabbit の指摘（`#select(i: Int | i = i)` が桁あふれする）を再現し、原因を調べると、どちらも main にある誤りだった。
  - 整数の集合の個数の上限に、整数を数えていなかった。`#kept`・`#(0..n)`・`#union(a, b)` でも、8個が4ビットで -8 になる。`select` に答えるようにしたことで、誤る式が増えていた。
  - `all i: 0..7 | i + 1 > 0` の `i` を、`scope Int` の中の値とみなしていた。

  個数と計算の上限を、束縛変数の範囲と整数の範囲を持って求めるように直した。乱数で作った整数の集合のモデルで `sat` と `explicit` を比べると、main は答えの出た818件中10件で食い違い、直した版は4,719件中0件だった。`examples/`・`fixtures/`・`evals/experiments/` のうち単独で読める335ファイル・381構成で、生成する Alloy が変わったのは2構成（`decoder-recovery` と `receipt-checkpoint`、どちらも全問 `holds`）だけだった。所有権モデルの Alloy は変わらないので、r1・r2 の判定はそのまま使える。[回帰試験](../../crates/idealis-check/tests/sat_integers.rs)

- `sat` と参照評価器の一致: `sat_select.rs` の7件（ガード・更新・性質・個数・`choose` の中の `select`、整数の sort、8〜47値の enum、上限を超えるモデル）。
- ralloy の全試験（Alloy 6.2.0 の答えの再生、列挙との一致を含む）が通る。
- atom の置き方: 列挙との一致を、階層の形を変えた33個の command で、lex-leader の有無の両方について調べる試験を足した。`sat/mod.rs` に誤りを1つずつ入れると、5種類すべてを検出した。

  | 誤り                                      | 検出した試験                           |
  | ----------------------------------------- | -------------------------------------- |
  | 個数の決まらない子も置く                  | 既存の corpus の比較2件、新しい試験2件 |
  | `in` の子も置く                           | 新しい試験だけ                         |
  | 兄弟を同じ atom に置く                    | 既存の corpus の比較2件、新しい試験    |
  | lex-leader が置いた atom も入れ替える     | 既存の corpus の比較1件、新しい試験    |
  | `abstract` でない親を子の個数の和とみなす | 新しい試験だけ                         |

- `examples/` と `fixtures/` の381モデルで、main で確定していた `sat` の答えは変わらなかった。main で対応外かエラーだった問いに、`holds` 36件・`reachable` 13件・`unreachable` 1件・`violated` 5件の答えが増えた（置き方を固定する前の版で数えた）。

## 速さ

atom の置き方の固定は、値の多い enum で効く。1つの変数と1手だけのモデルでは、47値が4.9秒から0.09秒になった（3つの問いの合計）。`omitsStore` の4手は31秒から1秒になった。

既存のモデルでは、遅くなったものもある。1つずつ2回測って速いほうを比べると、`event-source` は main の48.0秒に対し56.8秒（1.18倍）、`resume` は44.3秒に対し48.8秒（1.10倍）。ほかの10モデルは0.66〜1.13倍。どちらも変数消去を取り込む前の版で測った。

Alloy 6.2.0 同梱のモデル（`upstream_work`、予算500万、変数消去を取り込んだ main と比べた）では、158行のどれも答えが変わらない。仕事量が変わったのは16件で、13件は2〜76%減り、残る3件の差は10以下だった。ralloy の `core` の13ケースは、同じ版どうしでも時間が0.65〜1.59倍ぶれたので、速くなったとも遅くなったとも言えない。

## 次

`partial` の基準どおり、速さは別の plan にする。`forgetsZeroTurns` の6手が目標になる。

## 数えないもの

壊れた検査器は自分で入れた人工の誤りで、反例は Blood の未知のバグではない。`sat` の `holds` は手数を限った答えで、正しい検査器の証明は引き続き `idealis-check inductive` が受け持つ。
