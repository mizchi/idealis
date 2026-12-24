# 0184: `sat` で set selection を検査し、所有権モデルの反例を出す

[0183](../iterations/0183-blood-loops-structs.md) の所有権モデルは、正しい検査器の証明が `idealis-check inductive` で3秒以内に終わる。一方、規則を外した検査器と誤りを入れた検査器の反例は、2〜6手と短いのに、`idealis-check` のどの検査器からも出せなかった。

- `rprob`: 関係の候補が20組まで（`origins` は25組）。
- `reference`・`explicit`: 0182 の範囲に絞った `straight` でも170秒で終わらない。
- `sat`: `select` を対応外として断る。

0183 では、反例を手で書いたプログラムで代用し、実験のコードで再生した。

## 変更

1. `select` を Alloy の集合の内包へ写す。ralloy は内包をすでに解くので、変換側の拒否だけが残っていた。整数の sort を束縛する `select` は、量化と同じく scope の範囲に写す。
2. ralloy の signature の上限を16から62にする。型のマスクを64 bitにし、`Int` と `String` の2 bitを除いた数。所有権モデルは enum の値も1つずつ数えて41個。
3. 値が9個以上の enum は、Alloy の scope を書かず、子の数から導かせる。main では `error: signature scope exceeds 8` になる。
4. 全体が64 atomを超えるモデルは、探索の前に対応外と答える。

5. SAT は、個数の決まった静的な signature（`one sig` など）を、親の atom の先頭から宣言の順に置く。以前は、enum の値をどの atom に置くかまで探索していた。

5 は、1〜3 を試したあとで足した。値の多い enum が遅かったため（1つの変数と1手だけのモデルで、15値は29 ms、47値は4.9秒）。健全性の理由: 式は atom を signature と field を通してしか見ないので、最上位の signature の atom を入れ替えても、解は解に写る。個数 c の決まった子は、入れ替えで先頭の c 個に移せる。残った atom の入れ替えは子の置き場所を変えないので、その中で同じことを繰り返せる。lex-leader（0144）の入れ替えも、同じ signature に残った atom どうしに限る。列挙の側（`search.rs`）は、以前から同じ置き方をしている。

モデル `ownership.ideal` は変えない。

## 測る前に見たもの

試作で `withoutUseAfterMove`（1〜4手）と `omitsStore`（1〜4手）を走らせ、前者は2手、後者は4手で反例が出ることを見た。5 を足したあとにも、`omitsStore` の1〜4手と `withoutUseAfterMove` の2手を走らせ、答えは同じだった。この2構成は確認に数えない。残りの構成は見ていない。

`examples/` と `fixtures/` の381モデルを `--checker sat`（1モデル60秒まで、4並行）で main と比べた。main で確定していた答えは1つも変わらず、main で対応外かエラーだった問いに答えが増えた。5 を入れた版は、4並行では2モデル（`event-source`・`resume`）が60秒を超えて答えを失った（入れない版は51秒と44秒）。1つずつ2回測り、速いほうを比べると、`event-source` は main の48.0秒に対し56.8秒（1.18倍）、`resume` は44.3秒に対し48.8秒（1.10倍）。ほかに差の大きかった10モデルでは、5 を入れた版と入れない版の比は0.66〜1.13だった。

## 測り方

`cargo run --release --locked -- refute <run ID> --checker <idealis-check>`。4つずつ並行に走らせる。1つの問いの上限は600秒。

- 壊れた検査器の14構成と、何も拒否しない `memory`: `RefusedBeforeHazard` を `--checker sat --sat-steps k` で、k = 1 から反例が出るまで1つずつ増やす。k は6まで。
- 危険なプログラムを受理しない5構成（`blood`・`bystruct`・`fieldwise`・`withoutWholeMove`・`straight`）: k = 3。`holds` 以外は誤り。

反例は、`idealis-check` が各手を参照評価器の遷移と照合して読み戻したものだけを数える（読み戻せないものは `undecoded` として別に数える）。k で反例が出て k - 1 で `holds` なら、k が最短の手数。

保存してある反例（`fixtures/blood-ownership/witnesses.json`）を、ループに入る・次の回へ進む・出る・関数を終える手も1手と数えて直した手数は次のとおり。最短はこれ以下になる。

| 構成                   | 手数 | 構成               | 手数 |
| ---------------------- | ---: | ------------------ | ---: |
| `withoutUseAfterMove`  |    2 | `oneTurn`          |    4 |
| `withoutLiveView`      |    3 | `forgetsZeroTurns` |    6 |
| `withoutMutPlaceEmpty` |    2 | `turnLives`        |    5 |
| `withoutViewEscapes`   |    2 | `fieldForgets`     |    3 |
| `dropsElse`            |    3 | `keepForgets`      |    4 |
| `overwritesOnBranch`   |    4 | `omitsStore`       |    4 |
| `omitsCallWrite`       |    3 | `memory`           |    2 |
| `rebindForgets`        |    4 |                    |      |

## 判断

- `adopt`: 15構成すべてで、読み戻せる反例が表の手数以下で出て、正しい5構成がすべて `holds`。README の「列挙は使えない」を、`sat` を使う手順に書き換える。
- `revise`: 正しい構成で反例が出る、または表の手数を超えないと反例が出ない。変換の誤りとして原因を調べる。
- `partial`: 600秒の上限か仕事量の上限で答えが出ない構成がある。出た構成だけを README に書き、速さを別の plan にする。

正しさは、これとは別に `crates/idealis-check/tests/sat_select.rs`（参照評価器との一致）と、ralloy の全試験（Alloy 6.2.0 の答えとの一致）で確かめる。

## 数えないもの

壊れた検査器は、0182・0183 で自分で入れた人工の誤り。反例が出ても、Blood や実プロジェクトの未知のバグを見つけたことにはしない。`sat` の `holds` は k 手までの答えで、証明は引き続き `inductive` が受け持つ。
