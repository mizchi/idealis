### LIBRARY-LOAN-IS-RECORDED

rejects "copy lent to Aki but history is empty" {
  state { borrower = Copy0 -> Aki, everBorrowed = none }
}

rejects "copy lent to Ren but history is empty" {
  state { borrower = Copy0 -> Ren, everBorrowed = none }
}

admits "copy on loan and recorded" {
  state { borrower = Copy0 -> Aki, everBorrowed = Copy0 }
}

admits "nothing lent, nothing recorded" {
  state { borrower = none, everBorrowed = none }
}

admits "returned copy stays in history" {
  state { borrower = none, everBorrowed = Copy0 }
}

### LIBRARY-RETURN-KEEPS-RECORD

rejects "return erases the copy from history" {
  step giveBack(c = Copy0, m = Aki) {
    before { borrower = Copy0 -> Aki, everBorrowed = Copy0 }
    after { borrower = none, everBorrowed = none }
  }
}

rejects "return adds the copy to history" {
  step giveBack(c = Copy0, m = Ren) {
    before { borrower = Copy0 -> Ren, everBorrowed = none }
    after { borrower = none, everBorrowed = Copy0 }
  }
}

rejects "history erased even though borrower unchanged" {
  step giveBack(c = Copy0, m = Aki) {
    before { borrower = none, everBorrowed = Copy0 }
    after { borrower = none, everBorrowed = none }
  }
}

admits "return keeps history as is" {
  step giveBack(c = Copy0, m = Aki) {
    before { borrower = Copy0 -> Aki, everBorrowed = Copy0 }
    after { borrower = none, everBorrowed = Copy0 }
  }
}

### MICROBLOG-ACK-AFTER-WRITE

rejects "post acknowledged but never applied" {
  state { follows = Reader -> Author, authors = Earlier -> Author, offered = Earlier, accepted = Earlier, pending = none, inFlight = none, acked = Earlier, ackRequests = Earlier -> Initial, entries = none, applied = none, replayed = none, timeline_appliedOnInitial = none }
}

rejects "later post acknowledged while only earlier applied" {
  state { follows = Reader -> Author, authors = Earlier -> Author + Later -> Author, offered = Earlier + Later, accepted = Earlier + Later, pending = none, inFlight = none, acked = Earlier + Later, ackRequests = Earlier -> Initial + Later -> Initial, entries = Reader -> Earlier, applied = Earlier, replayed = none, timeline_appliedOnInitial = Earlier }
}

rejects "acked post has a timeline row but its application is not finished" {
  state { follows = Reader -> Author, authors = Earlier -> Author + Later -> Author, offered = Earlier + Later, accepted = Earlier + Later, pending = none, inFlight = none, acked = Later, ackRequests = none, entries = Reader -> Later, applied = Earlier, replayed = none, timeline_appliedOnInitial = Earlier }
}

admits "acknowledged after application" {
  state { follows = Reader -> Author, authors = Earlier -> Author, offered = Earlier, accepted = Earlier, pending = none, inFlight = none, acked = Earlier, ackRequests = Earlier -> Initial, entries = Reader -> Earlier, applied = Earlier, replayed = none, timeline_appliedOnInitial = Earlier }
}

admits "applied but not yet acknowledged" {
  state { follows = Reader -> Author, authors = Earlier -> Author, offered = Earlier, accepted = Earlier, pending = none, inFlight = Earlier -> Initial, acked = none, ackRequests = none, entries = Reader -> Earlier, applied = Earlier, replayed = none, timeline_appliedOnInitial = Earlier }
}

admits "nothing acknowledged, nothing applied" {
  state { follows = none, authors = none, offered = none, accepted = none, pending = none, inFlight = none, acked = none, ackRequests = none, entries = none, applied = none, replayed = none, timeline_appliedOnInitial = none }
}

### MICROBLOG-ACK-MATCHES-DELIVERY

rejects "retry acknowledged with only the initial attempt's request" {
  step queue_ack(p = Earlier, delivery = Retry) {
    before { follows = Reader -> Author, authors = Earlier -> Author, offered = Earlier, accepted = Earlier, pending = none, inFlight = Earlier -> Retry, acked = none, ackRequests = Earlier -> Initial, entries = Reader -> Earlier, applied = Earlier, replayed = none, timeline_appliedOnInitial = Earlier }
    after { follows = Reader -> Author, authors = Earlier -> Author, offered = Earlier, accepted = Earlier, pending = none, inFlight = none, acked = Earlier, ackRequests = Earlier -> Initial, entries = Reader -> Earlier, applied = Earlier, replayed = none, timeline_appliedOnInitial = Earlier }
  }
}

rejects "post acknowledged using another post's request" {
  step queue_ack(p = Earlier, delivery = Initial) {
    before { follows = Reader -> Author, authors = Earlier -> Author + Later -> Author, offered = Earlier + Later, accepted = Earlier + Later, pending = none, inFlight = Earlier -> Initial + Later -> Initial, acked = none, ackRequests = Later -> Initial, entries = Reader -> Earlier + Reader -> Later, applied = Earlier + Later, replayed = none, timeline_appliedOnInitial = Earlier + Later }
    after { follows = Reader -> Author, authors = Earlier -> Author + Later -> Author, offered = Earlier + Later, accepted = Earlier + Later, pending = none, inFlight = Later -> Initial, acked = Earlier, ackRequests = Later -> Initial, entries = Reader -> Earlier + Reader -> Later, applied = Earlier + Later, replayed = none, timeline_appliedOnInitial = Earlier + Later }
  }
}

rejects "stale initial request completes the in-flight retry" {
  step queue_ack(p = Earlier, delivery = Initial) {
    before { follows = Reader -> Author, authors = Earlier -> Author, offered = Earlier, accepted = Earlier, pending = none, inFlight = Earlier -> Retry, acked = none, ackRequests = Earlier -> Initial, entries = Reader -> Earlier, applied = Earlier, replayed = none, timeline_appliedOnInitial = Earlier }
    after { follows = Reader -> Author, authors = Earlier -> Author, offered = Earlier, accepted = Earlier, pending = none, inFlight = none, acked = Earlier, ackRequests = Earlier -> Initial, entries = Reader -> Earlier, applied = Earlier, replayed = none, timeline_appliedOnInitial = Earlier }
  }
}

rejects "acknowledged with no request at all" {
  step queue_ack(p = Earlier, delivery = Initial) {
    before { follows = Reader -> Author, authors = Earlier -> Author, offered = Earlier, accepted = Earlier, pending = none, inFlight = Earlier -> Initial, acked = none, ackRequests = none, entries = Reader -> Earlier, applied = Earlier, replayed = none, timeline_appliedOnInitial = Earlier }
    after { follows = Reader -> Author, authors = Earlier -> Author, offered = Earlier, accepted = Earlier, pending = none, inFlight = none, acked = Earlier, ackRequests = none, entries = Reader -> Earlier, applied = Earlier, replayed = none, timeline_appliedOnInitial = Earlier }
  }
}

admits "initial attempt acknowledged with its own request" {
  step queue_ack(p = Earlier, delivery = Initial) {
    before { follows = Reader -> Author, authors = Earlier -> Author, offered = Earlier, accepted = Earlier, pending = none, inFlight = Earlier -> Initial, acked = none, ackRequests = Earlier -> Initial, entries = Reader -> Earlier, applied = Earlier, replayed = none, timeline_appliedOnInitial = Earlier }
    after { follows = Reader -> Author, authors = Earlier -> Author, offered = Earlier, accepted = Earlier, pending = none, inFlight = none, acked = Earlier, ackRequests = Earlier -> Initial, entries = Reader -> Earlier, applied = Earlier, replayed = none, timeline_appliedOnInitial = Earlier }
  }
}

admits "retry acknowledged with the retry's request" {
  step queue_ack(p = Earlier, delivery = Retry) {
    before { follows = Reader -> Author, authors = Earlier -> Author, offered = Earlier, accepted = Earlier, pending = none, inFlight = Earlier -> Retry, acked = none, ackRequests = Earlier -> Initial + Earlier -> Retry, entries = Reader -> Earlier, applied = Earlier, replayed = none, timeline_appliedOnInitial = Earlier }
    after { follows = Reader -> Author, authors = Earlier -> Author, offered = Earlier, accepted = Earlier, pending = none, inFlight = none, acked = Earlier, ackRequests = Earlier -> Initial + Earlier -> Retry, entries = Reader -> Earlier, applied = Earlier, replayed = none, timeline_appliedOnInitial = Earlier }
  }
}

### MICROBLOG-REPLAY-KEEPS-ROWS

rejects "redelivery of applied post removes its row" {
  step timeline_apply(p = Earlier, author = Author) {
    before { follows = Reader -> Author, authors = Earlier -> Author, offered = Earlier, accepted = Earlier, pending = none, inFlight = Earlier -> Retry, acked = none, ackRequests = Earlier -> Initial, entries = Reader -> Earlier, applied = Earlier, replayed = none, timeline_appliedOnInitial = Earlier }
    after { follows = Reader -> Author, authors = Earlier -> Author, offered = Earlier, accepted = Earlier, pending = none, inFlight = Earlier -> Retry, acked = none, ackRequests = Earlier -> Initial, entries = none, applied = Earlier, replayed = Earlier, timeline_appliedOnInitial = Earlier }
  }
}

rejects "redelivery of applied post adds a row" {
  step timeline_apply(p = Earlier, author = Author) {
    before { follows = Reader -> Author, authors = Earlier -> Author, offered = Earlier, accepted = Earlier, pending = none, inFlight = Earlier -> Retry, acked = none, ackRequests = Earlier -> Initial, entries = none, applied = Earlier, replayed = none, timeline_appliedOnInitial = Earlier }
    after { follows = Reader -> Author, authors = Earlier -> Author, offered = Earlier, accepted = Earlier, pending = none, inFlight = Earlier -> Retry, acked = none, ackRequests = Earlier -> Initial, entries = Reader -> Earlier, applied = Earlier, replayed = Earlier, timeline_appliedOnInitial = Earlier }
  }
}

rejects "redelivery of applied post drops another post's row" {
  step timeline_apply(p = Earlier, author = Author) {
    before { follows = Reader -> Author, authors = Earlier -> Author + Later -> Author, offered = Earlier + Later, accepted = Earlier + Later, pending = none, inFlight = Earlier -> Retry, acked = Later, ackRequests = Earlier -> Initial + Later -> Initial, entries = Reader -> Earlier + Reader -> Later, applied = Earlier + Later, replayed = none, timeline_appliedOnInitial = Earlier + Later }
    after { follows = Reader -> Author, authors = Earlier -> Author + Later -> Author, offered = Earlier + Later, accepted = Earlier + Later, pending = none, inFlight = Earlier -> Retry, acked = Later, ackRequests = Earlier -> Initial + Later -> Initial, entries = Reader -> Earlier, applied = Earlier + Later, replayed = Earlier, timeline_appliedOnInitial = Earlier + Later }
  }
}

rejects "redelivery of applied post adds a row for the author" {
  step timeline_apply(p = Earlier, author = Author) {
    before { follows = Reader -> Author, authors = Earlier -> Author, offered = Earlier, accepted = Earlier, pending = none, inFlight = Earlier -> Retry, acked = none, ackRequests = Earlier -> Initial, entries = Reader -> Earlier, applied = Earlier, replayed = none, timeline_appliedOnInitial = Earlier }
    after { follows = Reader -> Author, authors = Earlier -> Author, offered = Earlier, accepted = Earlier, pending = none, inFlight = Earlier -> Retry, acked = none, ackRequests = Earlier -> Initial, entries = Reader -> Earlier + Author -> Earlier, applied = Earlier, replayed = Earlier, timeline_appliedOnInitial = Earlier }
  }
}

admits "redelivery of applied post keeps rows" {
  step timeline_apply(p = Earlier, author = Author) {
    before { follows = Reader -> Author, authors = Earlier -> Author, offered = Earlier, accepted = Earlier, pending = none, inFlight = Earlier -> Retry, acked = none, ackRequests = Earlier -> Initial, entries = Reader -> Earlier, applied = Earlier, replayed = none, timeline_appliedOnInitial = Earlier }
    after { follows = Reader -> Author, authors = Earlier -> Author, offered = Earlier, accepted = Earlier, pending = none, inFlight = Earlier -> Retry, acked = none, ackRequests = Earlier -> Initial, entries = Reader -> Earlier, applied = Earlier, replayed = Earlier, timeline_appliedOnInitial = Earlier }
  }
}

admits "first application adds a row" {
  step timeline_apply(p = Earlier, author = Author) {
    before { follows = Reader -> Author, authors = Earlier -> Author, offered = Earlier, accepted = Earlier, pending = none, inFlight = Earlier -> Initial, acked = none, ackRequests = none, entries = none, applied = none, replayed = none, timeline_appliedOnInitial = none }
    after { follows = Reader -> Author, authors = Earlier -> Author, offered = Earlier, accepted = Earlier, pending = none, inFlight = Earlier -> Initial, acked = none, ackRequests = none, entries = Reader -> Earlier, applied = Earlier, replayed = none, timeline_appliedOnInitial = Earlier }
  }
}

### MICROBLOG-READ-RESPECTS-FOLLOW

rejects "reader unfollowed author but reads remaining row" {
  step timeline_read(reader = Reader, p = Earlier, author = Author) {
    before { follows = none, authors = Earlier -> Author, offered = Earlier, accepted = Earlier, pending = none, inFlight = none, acked = Earlier, ackRequests = Earlier -> Initial, entries = Reader -> Earlier, applied = Earlier, replayed = none, timeline_appliedOnInitial = Earlier }
    after { follows = none, authors = Earlier -> Author, offered = Earlier, accepted = Earlier, pending = none, inFlight = none, acked = Earlier, ackRequests = Earlier -> Initial, entries = Reader -> Earlier, applied = Earlier, replayed = none, timeline_appliedOnInitial = Earlier }
  }
}

rejects "only the author follows the reader, not the other way" {
  step timeline_read(reader = Reader, p = Earlier, author = Author) {
    before { follows = Author -> Reader, authors = Earlier -> Author, offered = Earlier, accepted = Earlier, pending = none, inFlight = none, acked = Earlier, ackRequests = Earlier -> Initial, entries = Reader -> Earlier, applied = Earlier, replayed = none, timeline_appliedOnInitial = Earlier }
    after { follows = Author -> Reader, authors = Earlier -> Author, offered = Earlier, accepted = Earlier, pending = none, inFlight = none, acked = Earlier, ackRequests = Earlier -> Initial, entries = Reader -> Earlier, applied = Earlier, replayed = none, timeline_appliedOnInitial = Earlier }
  }
}

rejects "reader follows only themself and reads author's later post" {
  step timeline_read(reader = Reader, p = Later, author = Author) {
    before { follows = Reader -> Reader, authors = Earlier -> Author + Later -> Author, offered = Earlier + Later, accepted = Earlier + Later, pending = none, inFlight = none, acked = Earlier + Later, ackRequests = Earlier -> Initial + Later -> Initial, entries = Reader -> Earlier + Reader -> Later, applied = Earlier + Later, replayed = none, timeline_appliedOnInitial = Earlier + Later }
    after { follows = Reader -> Reader, authors = Earlier -> Author + Later -> Author, offered = Earlier + Later, accepted = Earlier + Later, pending = none, inFlight = none, acked = Earlier + Later, ackRequests = Earlier -> Initial + Later -> Initial, entries = Reader -> Earlier + Reader -> Later, applied = Earlier + Later, replayed = none, timeline_appliedOnInitial = Earlier + Later }
  }
}

admits "reader currently follows author and reads row" {
  step timeline_read(reader = Reader, p = Earlier, author = Author) {
    before { follows = Reader -> Author, authors = Earlier -> Author, offered = Earlier, accepted = Earlier, pending = none, inFlight = none, acked = Earlier, ackRequests = Earlier -> Initial, entries = Reader -> Earlier, applied = Earlier, replayed = none, timeline_appliedOnInitial = Earlier }
    after { follows = Reader -> Author, authors = Earlier -> Author, offered = Earlier, accepted = Earlier, pending = none, inFlight = none, acked = Earlier, ackRequests = Earlier -> Initial, entries = Reader -> Earlier, applied = Earlier, replayed = none, timeline_appliedOnInitial = Earlier }
  }
}

### MICROBLOG-INDEXED-POSTS-COMMITTED

rejects "row for a post with no recorded author" {
  state { follows = Reader -> Author, authors = none, offered = none, accepted = none, pending = none, inFlight = none, acked = none, ackRequests = none, entries = Reader -> Earlier, applied = none, replayed = none, timeline_appliedOnInitial = none }
}

rejects "row for later post while only earlier is committed" {
  state { follows = Reader -> Author, authors = Earlier -> Author, offered = Earlier, accepted = Earlier, pending = none, inFlight = none, acked = none, ackRequests = none, entries = Reader -> Earlier + Reader -> Later, applied = Earlier, replayed = none, timeline_appliedOnInitial = Earlier }
}

rejects "author's own row refers to an uncommitted post" {
  state { follows = none, authors = Earlier -> Author, offered = Earlier, accepted = none, pending = none, inFlight = none, acked = none, ackRequests = none, entries = Author -> Later, applied = none, replayed = none, timeline_appliedOnInitial = none }
}

admits "rows refer only to committed posts" {
  state { follows = Reader -> Author, authors = Earlier -> Author + Later -> Author, offered = Earlier + Later, accepted = Earlier + Later, pending = none, inFlight = none, acked = Earlier + Later, ackRequests = Earlier -> Initial + Later -> Initial, entries = Reader -> Earlier + Reader -> Later, applied = Earlier + Later, replayed = none, timeline_appliedOnInitial = Earlier + Later }
}

admits "committed post with no rows" {
  state { follows = none, authors = Later -> Author, offered = none, accepted = none, pending = none, inFlight = none, acked = none, ackRequests = none, entries = none, applied = none, replayed = none, timeline_appliedOnInitial = none }
}
