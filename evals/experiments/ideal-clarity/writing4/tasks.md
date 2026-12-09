# `.ideal` を書く課題（値の型、遷移の性質、部品の接続）

3つの課題それぞれで、モデルを書く。V7 と V8 は `.ideal` を1ファイル、V9 は指定したファイル一式を書く。名前（モデル、型とその要素・フィールド、`var`、`behavior` とその引数、性質、ファイル、名前空間）は指定どおりにする。各操作がいつ実行でき、何を変えるかは書いていない。業務の決まりから決める。

採点では、書いたモデルの末尾（V9 は `system.ideal` の末尾）に、指定した名前だけを使う性質を足して検査器にかけ、正しいモデルと同じ判定になるかを見る。足す性質には、決まりを守る状態だけに着くか、操作が決まりどおりに状態を変えるかを問うものがある。指定にない `var` や `behavior` を足してよいが、指定した名前の意味を変えない。

## V7 返金（ファイル名 `refund.ideal`）

- `model Refund`
- `data Amount`: 0 から 2 の整数を包む金額の型。範囲は型の制約として書く。
- `data Claim`: フィールド `paid`（支払額、`Amount`）と `refund`（返金額、`Amount`）の組。返金額は支払額以下で、これも型の制約として書く。
- `var claim`: 返金の申請（高々1つの `Claim`）。`var refunded`: 返金済みの額（ちょうど1つの0以上の整数）。
- `behavior submit(p: Amount, r: Amount)`、`behavior pay()`、`behavior amend()`、`behavior close()`
- 決まり:
  - 初めは申請がなく、返金済みの額は 0。
  - 申請がないときだけ、支払額 `p` と返金額 `r` で申請できる。返金額が支払額を超える申請は受け付けない。
  - 返金は1ずつ払い、返金済みの額は返金額を超えない。
  - 返金額を1減らせる。ただし返金済みの額より少なくはできない。支払額と返金済みの額は変わらない。
  - 返金額まで払い終えた申請は閉じられる。閉じると申請はなくなり、返金済みの額は 0 に戻る。
- 性質:
  - `invariant WithinRefund`: 申請があれば、返金済みの額は返金額以下。成り立つ（`holds`）。
  - `reachable FullRefund`: 支払額 2・返金額 2 の申請で、2 を返金済みの状態。到達できる（`reachable`）。
  - `reachable AmendedAfterPay`: 支払額 2・返金額 1 の申請で、1 を返金済みの状態。到達できる（`reachable`）。
- 整数の範囲は 0 から 2。`steps` は 6。

## V8 担当の引き継ぎ（ファイル名 `handover.ideal`）

- `model Handover`
- `enum Ticket = T1 | T2`、`enum Agent = A1 | A2`
- `var owner`: チケットごとの担当者（高々1人）。`var load`: 担当者ごとの受け持ちのチケットの集合。
- `behavior take(t: Ticket, a: Agent)`、`behavior handover(t: Ticket, a: Agent)`、`behavior sloppyHandover(t: Ticket, a: Agent)`
- 決まり:
  - 初めはどのチケットにも担当者がおらず、誰も何も受け持っていない。
  - 担当者のいないチケットを、`a` が受け持つ。
  - 担当者のいるチケットを、いまの担当者でない `a` に引き継ぐ。前の担当者の受け持ちから外れ、`a` の受け持ちに加わる。
  - `sloppyHandover` は、実装にある誤りを再現する操作。`handover` と同じときに実行でき、担当者を `a` にして `a` の受け持ちに加えるが、前の担当者の受け持ちから外し忘れる。
- 性質（`transition` は指定した操作の1歩ごとに評価する）:
  - `transition HandoverMoves`（`handover` の1歩）: 引き継ぐ前の担当者の受け持ちに、引き継いだ後はそのチケットがない。`a` の受け持ちにはある。成り立つ（`holds`）。
  - `transition SloppyMoves`（`sloppyHandover` の1歩）: `HandoverMoves` と同じ内容。判定は書く人が考える。
  - `transition HandoverKeepsOthers`（`handover` の1歩）: 引き継ぐ前の担当者の受け持ちは、引き継いだ後、そのチケットが抜けただけになる。成り立つ（`holds`）。
  - `invariant Consistent`: どのチケットとどの担当者についても、担当者であることと受け持ちに含まれることが一致する。判定は書く人が考える。
- `steps` は 4。

## V9 受付と処理の部品（ディレクトリ `intake/`）

受付の部品1つと処理の部品2つを、共有の受付箱でつなぐ。部品の本体は名前の前に `@` を付けて書き、接続すると名前空間の名前が前に付く（`left` の `@done` は `left_done`）。

- ファイル（すべて `intake/` の直下）:
  - `types.ideal`: `enum Job = J1 | J2`
  - `inbox-interface.ideal`: 部品から見た共有の受付箱 `inbox`（仕事の集合）を宣言する。
  - `front.ideal` と `front.component.json`: 受付の部品。
  - `worker.ideal` と `worker.component.json`: 処理の部品。
  - `system.ideal`: `model Intake`。共有の受付箱 `var inbox`（仕事の集合）、その初期値、下の性質、`scope` を書く。
  - `model.project.json`: `system.ideal` と `types.ideal`、受付の部品を名前空間 `front` で1つ、処理の部品を名前空間 `left` と `right` で2つ接続する。3つとも受付箱を `inbox` につなぐ。
- 受付の部品: `var @seen`（受け付けたことのある仕事の集合）、`behavior @accept(j: Job)`、`behavior @withdraw(j: Job)`。受付箱に書き込む。
- 処理の部品: `var @done`（処理した仕事の集合）、`behavior @process(j: Job)`。受付箱を読むだけで、書き込まない。
- 決まり:
  - 初めは受付箱は空で、受け付けた仕事も処理した仕事もない。
  - 受け付けたことのない仕事を受け付けると、受付箱に入る。
  - 受付箱にある仕事を取り下げると、受付箱から出る。受け付けた記録は残り、同じ仕事は二度と受け付けない。
  - 処理の部品は、受付箱にあって自分がまだ処理していない仕事を処理する。処理しても受付箱は変わらない。2つの処理の部品は互いの処理を知らない。
- 性質:
  - 処理の部品の `invariant @OnlyFromInbox`: 自分が処理した仕事はすべて受付箱にある。接続後は `left_OnlyFromInbox` と `right_OnlyFromInbox` になる。判定は書く人が考える。
  - `system.ideal` の `invariant InboxWasAccepted`: 受付箱の仕事はすべて受け付けたことがある。成り立つ（`holds`）。
  - `system.ideal` の `reachable BothBusy`: 両方の処理の部品が何か処理した。到達できる（`reachable`）。
  - `system.ideal` の `reachable ProcessedTwice`: 両方の処理の部品が処理した仕事がある。判定は書く人が考える。
- `steps` は 4。
