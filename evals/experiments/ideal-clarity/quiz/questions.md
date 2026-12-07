# `.ideal` の読み取りクイズ

各問について、検査器を実行せずに、モデルを読んで検査器の判定を予測する。判定は `holds` / `violated`（invariant・transition・leads_to）か、`reachable` / `unreachable`（reachable）で答える。Q4 だけは選択肢から選ぶ。

変異版のファイルは、元のファイルの記載の箇所だけを変えたもの。

| 問  | ファイル                      | 性質                         | 変えた箇所                                                                                  |
| --- | ----------------------------- | ---------------------------- | ------------------------------------------------------------------------------------------- |
| Q1  | `retry.ideal`                 | `RetryPreservesEffect`       | なし                                                                                        |
| Q2  | `retry.ideal`                 | `LostAfterCommit`            | なし                                                                                        |
| Q3  | `retry-union.ideal`           | `RetryPreservesEffect`       | `deliver` の `effects` の更新を、受付済みかによらず `effects + request -> Posted` にした    |
| Q4  | `retry-duplicate.ideal`       | `RetryPreservesEffect`       | 受付済みの要求には `effects + request -> Duplicate` を加えるようにした                      |
| Q5  | `outbox.ideal`                | `CommittedIsRecoverable`     | なし                                                                                        |
| Q6  | `outbox-weak-send.ideal`      | `QueuedEventuallyDelivered`  | `strong send(*)` を `weak send(*)` にした                                                   |
| Q7  | `outbox-keep-pending.ideal`   | `BothFinalized`              | `finalize` が `pending` から取り除かないようにした                                          |
| Q8  | `outbox-keep-sent.ideal`      | `QueuedEventuallyDelivered`  | `crash` が `sent` を空にしないようにした                                                    |
| Q9  | `semaphore.ideal`             | `HeadGetsCapacity`           | なし                                                                                        |
| Q10 | `semaphore-no-grant.ideal`    | `HeadGetsCapacity`           | `with` から `weak grant(*)` を外した                                                        |
| Q11 | `semaphore-no-capacity.ideal` | `EachPermitHasOneHolder`     | `grant` のガードから空きの数の条件を外した                                                  |
| Q12 | `semaphore.ideal`             | `HeavyWaitingWithOneFree`    | なし                                                                                        |

Q4 の選択肢:

- (a) `violated` で、反例のトレースが付く
- (b) `holds`。多重度に反する更新を含む遷移は起きないものとして扱われ、診断は付かない
- (c) `holds`。ただし多重度に反する状態に達したことを示す診断が付く
- (d) 型や多重度の静的な誤りとして、検査の前に拒否される

回答は次の JSON で返す。`reason` は1〜2文。

```json
{ "Q1": { "answer": "holds", "reason": "..." }, "Q4": { "answer": "c", "reason": "..." } }
```
