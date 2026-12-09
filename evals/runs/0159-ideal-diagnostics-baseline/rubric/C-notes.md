# 判定者 C の所見（DDD で要件を書く設計者、ideal 初心者）

## 人間にとって最も難しかった種類

1. **実行時（r3, r4: scope_exit）** が最も難しい。出力は `scope_exit` と `depth` だけで、witness の trace も `null`。どの変数がどの値で範囲を出たのか、どの behavior がそれを起こしたのかが分からない。r4 では `Empty` が `reachable` と合格のように表示される一方で、`Declarations` が `unknown` になっており、何が問題なのか読み取れない。
2. **型（t1, t2, t3）** も厳しい。位置が behavior や init の先頭（`7:1`、`6:1`、`5:1`）を指し、問題の式を指さない。`set operation of different arities` は Alloy 系の用語で、設計者は `->` と `+` の優先順位の問題だと気づけない。`unknown name Draft` は宣言済みの名前に対して出ているので、むしろ誤解を招く。例外は t4 で、位置・規則・直し方まで揃っており、これが目標の水準になる。
3. **構文（p1〜p5）** は位置こそ正確だが、`expected a name` / `expected =` / `expected strong` はパーサ内部の期待トークンをそのまま出している。「末尾カンマは書けない」「update の代入は改行で区切る」「let は代入より前に置く」「公平性はこう並べる」という言語の規則が表に出ないので、何を直せばよいか分からない。p2 の `expected |` に従って `|` を入れると、誤った修正になる。
4. **宣言違反（r1, r2）** は witness の trace から推測できるので比較的ましだが、どの宣言（`Slot` の where か、`loans` の lone か）が破れたのかは書かれていない。

## 出力形式が難しくしていた点

- **JSON の羅列**: 検査結果が質問ごとの JSON で出力され、`verdict` / `coverage` / `disagreement` など本題と関係ないフィールドが多い。違反の中身を知るには、別途 `witness` コマンドを実行する必要がある。
- **位置がない**: 実行時の診断には行・列も宣言名もない。
- **専門用語**: `declaration_violation`、`scope_exit`、`arity`、`sort`、`depth` は検証の専門家向けの言葉。
- **矛盾して見える結果**: `reachable` と `declaration_violation` が同時に出ても、どちらを信じればよいか説明がない。

## 人間向けメッセージに必要なもの

1. 問題の式そのものを指す位置（行・列）と、その行の抜粋。
2. 宣言名と behavior 名（例: 「`Slot` の where `start.value <= end.value` が `book(s=1, e=0)` の後に破れた」）。
3. 破った規則を平文で書く（例: 「レコードの末尾にカンマは書けない」「`lone` の関係に `+` で2つ目を足した」「`total` が `scope Int = 0..2` を超えた」）。
4. 違反に至る最短の trace を、表形式など人間が読める形で自動的に添える。
5. 修正の候補（例: 「`no b.loans` を guard に加える」「`(c.used + 1)` を括弧で囲む」「`Draft()`」）。
6. 機械向けの JSON はオプションに分け、既定ではテキストで要約する。
