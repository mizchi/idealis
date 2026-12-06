# Example authoring brief (plan 0145)

You write examples for natural-language rules ("laws"). Each example is a concrete
state, or a concrete step from one state to the next, together with a verdict:

- `rejects`: if this state or step happened, it would break the rule as worded.
- `admits`: this state or step is allowed by the rule as worded.

Judge only by the rule's wording and the vocabulary below. It does not matter
whether the real system could ever reach the state; a state the system can never
reach is still a good `rejects` example if it would break the rule.
Write at least two `rejects` and at least one `admits` per law. Make the
`rejects` examples break the rule in different ways where the wording allows it.

## Syntax

A state example (for a law judged on states):

    rejects "short description" {
      state { relationA = none, relationB = X0 -> Y0 + X1 -> Y1, relationC = X0 + X1 }
    }

A step example (for a law judged on steps of a named action):

    admits "short description" {
      step actionName(param1 = X0, param2 = Y0) {
        before { relationA = ..., relationB = ... }
        after { relationA = ..., relationB = ... }
      }
    }

- A value is `none`, an atom `X0`, a pair `X0 -> Y0`, or several joined by `+`.
- Give EVERY relation listed for the model in every state (`state`, `before`, `after`).
- Respect the types and multiplicities: `A -> lone B` allows at most one B per A;
  `set A` is any subset.
- Use only the atoms listed.

## Output

For each law ID, output the example blocks only (no surrounding `law { }`),
under a heading `### <law ID>`. Add no other prose.

---

## Model 1: Library

Atoms: `Copy0` (Copy), `Aki`, `Ren` (Member).

Relations:
- `borrower: Copy -> lone Member` — who currently borrows each copy.
- `everBorrowed: set Copy` — copies that have ever been lent (the loan history).

Actions: `borrow(c: Copy, m: Member)`, `giveBack(c: Copy, m: Member)`.

### LIBRARY-LOAN-IS-RECORDED (judged on states)
- en: In every reachable state, every copy on loan is in the loan history.
- ja: 到達するすべての状態で、貸出中の本が履歴に載っている。

### LIBRARY-RETURN-KEEPS-RECORD (judged on steps of `giveBack`)
- en: Returning a copy does not change the loan history.
- ja: 返却しても履歴が変わらない。

---

## Model 2: Workers microblog

A post Worker sends committed posts to a Queue; a consumer Worker applies them to
followers' timelines. Cloudflare Queues may redeliver and do not guarantee order.

Atoms: `Author`, `Reader` (User); `Earlier`, `Later` (Post); `Initial`, `Retry` (Delivery).

Relations (all twelve must be given in every state):
- `follows: User -> set User` — reader -> author: current following relationship.
- `authors: Post -> lone User` — the author recorded for each committed post.
- `offered: set Post` — committed posts handed off for queue admission.
- `accepted: set Post` — posts already admitted by the delivery queue.
- `pending: Post -> lone Delivery` — queue: delivery attempt waiting to be delivered.
- `inFlight: Post -> lone Delivery` — queue: delivery attempt currently delivered to the consumer.
- `acked: set Post` — queue: posts whose delivery has been acknowledged.
- `ackRequests: Post -> set Delivery` — post and delivery-attempt pairs for which the consumer requested acknowledgement.
- `entries: User -> set Post` — timeline rows: a reader and a post indexed for that reader.
- `applied: set Post` — posts whose first application to the timeline has finished.
- `replayed: set Post` — owned by the timeline component.
- `timeline_appliedOnInitial: set Post` — owned by the timeline component (posts applied on their initial delivery).

Actions:
- `users_follow(reader: User, author: User)`, `users_unfollow(reader: User, author: User)`
- `posts_publish(p: Post, author: User)`, `relay_offer(p: Post)`
- `queue_enqueue(p: Post)`, `queue_deliver(p: Post, delivery: Delivery)`, `queue_retry(p: Post)`,
  `queue_ack(p: Post, delivery: Delivery)`
- `timeline_apply(p: Post, author: User)`, `timeline_read(reader: User, p: Post, author: User)`
- `consumer_requestAck(p: Post, delivery: Delivery)`

Terms:
- delivery attempt: an initial or retry delivery of a post.
- timeline row: a pair of a reader and a post indexed for that reader.
- follow relationship: a current following relationship between a reader and an author.

Background (from the project's README, Japanese):

| 部品                              | 所有する状態                       | 他の部品から読む状態         |
| --------------------------------- | ---------------------------------- | ---------------------------- |
| [ユーザーとフォロー](users.ideal) | フォロー関係                       |                              |
| [投稿](posts.ideal)               | 確定した投稿と著者                 |                              |
| [送信 relay](relay.ideal)         | Queue への送信要求                 | 確定した投稿、Queue 受理済み |
| [Queue](queue.ideal)              | 受理済み、待機中、配信中、ACK 済み | 送信要求、ACK 要求           |
| [タイムライン](timeline.ideal)    | ユーザーごとの索引行、反映済み     | 著者、フォロー関係、配信中   |
| [consumer](consumer.ideal)        | 配信 ID ごとの ACK 要求            | タイムライン反映済み、配信中 |

## ACK の呼び出し

consumer が配信中の投稿と反映済みの集合を読み、両方に該当するとき `requestAck(post, delivery)` で要求を出す。Queue は現在配信中の組に対応する要求を照合し、その配信を完了状態にする。要求は観測履歴に残す。初回の要求を発行した後、ACK が届く前に再配信へ進む経路があり、その場合は再配信用の要求が必要。論理的な投稿 ID は索引行の重複防止、配信 ID は ACK の照合に使う。

Queue の読み取り接続は送信要求と ACK 要求の二つ。フォロー関係、投稿の著者、永続化条件を持つのはアプリケーション側で、consumer だけが ACK 要求を発行できる。relay が ACK 要求を書こうとする対照は `relay_offer cannot write ackRequests` と探索前に拒否された。

`requestAck` と `ack` は別々のステップとして検査する。この分け方で直接のメソッド呼び出しに相当する流れを試した。送信と処理を一手で行う構文を設ける場合は、同期呼び出しとして別に意味を決められる。

## 検査する範囲

Author が Earlier と Later をこの順で投稿し、relay も Earlier を先に Queue に渡す。Reader が Author をフォローしたり解除したりする。各投稿の配信は初回と再配信1回に絞る。同じ ID の Queue 内の複数コピーや同時 consumer 実行は集約する。`Delivery` はアプリ内の要求の対応を検査するモデルの識別子。フォロー関係は索引への反映時と取得時に読み、`read` は1件を返す操作を表す。配信の最終到達、バッチの部分成功、DLQ、タイムラインの表示順とページングは今後の検査範囲。

初回試作は両方のユーザーを投稿者や読み手にできたが、故障版の探索が20万状態の予算内に収まらなかった。投稿者と読み手を固定して、このケースの正常経路と反例を照合した。


### MICROBLOG-ACK-AFTER-WRITE (judged on states)
- en: A delivery can be acknowledged only after the post has been applied to the timeline.
- ja: タイムラインへの反映処理を済ませてから配信を ACK する。

### MICROBLOG-ACK-MATCHES-DELIVERY (judged on steps of `queue_ack`)
- en: An acknowledgement request applies only to the same post and delivery attempt.
- ja: ACK 要求は、同じ投稿の同じ配信試行にだけ使える。

### MICROBLOG-REPLAY-KEEPS-ROWS (judged on steps of `timeline_apply`)
- en: Redelivery of an already applied post leaves timeline rows unchanged.
- ja: 反映済みの投稿を再配信しても、タイムライン行は変わらない。

### MICROBLOG-READ-RESPECTS-FOLLOW (judged on steps of `timeline_read`)
- en: A reader cannot view a post from an author they no longer follow, even if a timeline row remains.
- ja: タイムライン行が残っていても、現在フォローしていない投稿者の投稿は読めない。

### MICROBLOG-INDEXED-POSTS-COMMITTED (judged on states)
- en: Every timeline entry refers to a committed post.
- ja: タイムラインに載る投稿はすべて保存済みである。
