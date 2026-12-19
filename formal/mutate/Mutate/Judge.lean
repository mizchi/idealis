/-
`judge`, the totals and the score of `crates/idealis-check/src/mutate.rs`.

A question is what `judge` reads of one property: its expectation (none
when the property has no expected answer), and the checkers' response to
the candidate. `skipped` is `Error::UnsupportedSkipped`, `error` is any
other checker error. An answer is definite or not, and `failed` is a
verdict of `Verdict::Error`. Verdicts are any type with equality, as the
Rust code compares them by name.
-/
set_option autoImplicit false
set_option warningAsError true

namespace Mutate

structure Answer (V : Type) where
  verdict : V
  definite : Bool
  failed : Bool

inductive Response (V : Type) where
  | skipped
  | error
  | answered (answers : List (Answer V))

structure Question (V : Type) where
  name : Nat
  expected : Option V
  response : Response V

inductive Outcome where
  | killed (by_ : Nat)
  | survived
  | unknown (first : Nat)
  | invalid
  deriving DecidableEq, Repr

variable {V : Type} [DecidableEq V]

def mismatches (e : V) (as : List (Answer V)) : Bool :=
  as.any fun a => a.definite && a.verdict != e

def unsettled (as : List (Answer V)) : Bool :=
  as.any (·.failed) || !as.any (·.definite)

def judgeFrom (unknown : Option Nat) : List (Question V) → Outcome
  | [] => match unknown with
    | some n => .unknown n
    | none => .survived
  | q :: qs => match q.expected, q.response with
    | none, _ | some _, .skipped => judgeFrom unknown qs
    | some _, .error => judgeFrom (unknown <|> some q.name) qs
    | some e, .answered as =>
      if mismatches e as then .killed q.name
      else if unsettled as then judgeFrom (unknown <|> some q.name) qs
      else judgeFrom unknown qs

def judge (qs : List (Question V)) : Outcome := judgeFrom none qs

/-- A property kills the candidate: a definite answer is not the expected one. -/
def Kills (q : Question V) : Prop :=
  ∃ e as, q.expected = some e ∧ q.response = .answered as ∧ mismatches e as = true

/-- A property that neither kills nor settles the candidate. -/
def Unsettled (q : Question V) : Prop :=
  ∃ e, q.expected = some e ∧
    (q.response = .error ∨ ∃ as, q.response = .answered as ∧ mismatches e as = false ∧
      unsettled as = true)

theorem judgeFrom_killed (u : Option Nat) (qs : List (Question V)) (n : Nat) :
    judgeFrom u qs = .killed n ↔
      ∃ pre q post, qs = pre ++ q :: post ∧ q.name = n ∧ Kills q ∧ ∀ p ∈ pre, ¬ Kills p := by
  induction qs generalizing u with
  | nil =>
    constructor
    · intro h; cases u <;> simp [judgeFrom] at h
    · rintro ⟨pre, q, post, h, -⟩; simp at h
  | cons q qs ih =>
    rcases q with ⟨name, expected, response⟩
    constructor
    · intro h
      have tail : ∀ u', judgeFrom u' qs = .killed n → ¬ Kills ⟨name, expected, response⟩ →
          ∃ pre q' post, ⟨name, expected, response⟩ :: qs = pre ++ q' :: post ∧ q'.name = n ∧
            Kills q' ∧ ∀ p ∈ pre, ¬ Kills p := by
        intro u' h' hk
        obtain ⟨pre, q', post, rfl, hn, hq, hpre⟩ := (ih u').1 h'
        refine ⟨⟨name, expected, response⟩ :: pre, q', post, rfl, hn, hq, ?_⟩
        intro p hp; simp at hp; rcases hp with rfl | hp
        · exact hk
        · exact hpre p hp
      cases expected with
      | none => exact tail u h (by rintro ⟨e, as, he, -⟩; cases he)
      | some e =>
        cases response with
        | skipped => exact tail u h (by rintro ⟨e, as, -, hr, -⟩; cases hr)
        | error => exact tail _ h (by rintro ⟨e, as, -, hr, -⟩; cases hr)
        | answered as =>
          simp only [judgeFrom] at h
          by_cases hm : mismatches e as = true
          · simp [hm] at h
            exact ⟨[], _, qs, rfl, h, ⟨e, as, rfl, rfl, hm⟩, by simp⟩
          · have hk : ¬ Kills ⟨name, some e, .answered as⟩ := by
              rintro ⟨e', as', he, hr, hm'⟩; cases he; cases hr; exact hm hm'
            simp [hm] at h
            split at h
            · exact tail _ h hk
            · exact tail _ h hk
    · rintro ⟨pre, q', post, hqs, hn, hq, hpre⟩
      cases pre with
      | nil =>
        simp at hqs; obtain ⟨rfl, rfl⟩ := hqs
        obtain ⟨e, as, he, hr, hm⟩ := hq
        simp at he hr; subst he hr
        simp [judgeFrom, hm]; exact hn
      | cons p pre =>
        simp at hqs; obtain ⟨rfl, rfl⟩ := hqs
        have hp : ¬ Kills ⟨name, expected, response⟩ := hpre _ (by simp)
        have rest : ∀ u', judgeFrom u' (pre ++ q' :: post) = .killed n :=
          fun u' => (ih u').2 ⟨pre, q', post, rfl, hn, hq, fun x hx => hpre x (by simp [hx])⟩
        cases expected with
        | none => exact rest u
        | some e =>
          cases response with
          | skipped => exact rest u
          | error => exact rest _
          | answered as =>
            have hm : mismatches e as = false := by
              cases h : mismatches e as
              · rfl
              · exact absurd ⟨e, as, rfl, rfl, h⟩ hp
            simp only [judgeFrom, hm, Bool.false_eq_true, ite_false]
            split <;> exact rest _

/-- A candidate is killed by the first property that kills it, and by a
property only when it kills it. -/
theorem judge_killed (qs : List (Question V)) (n : Nat) :
    judge qs = .killed n ↔
      ∃ pre q post, qs = pre ++ q :: post ∧ q.name = n ∧ Kills q ∧ ∀ p ∈ pre, ¬ Kills p :=
  judgeFrom_killed none qs n

/-- Whether a candidate is killed does not depend on the unsettled properties
or their order: it is killed when any property kills it. -/
theorem judge_killed_iff_any (qs : List (Question V)) :
    (∃ n, judge qs = .killed n) ↔ ∃ q ∈ qs, Kills q := by
  constructor
  · rintro ⟨n, h⟩
    obtain ⟨pre, q, post, rfl, -, hq, -⟩ := (judge_killed qs n).1 h
    exact ⟨q, by simp, hq⟩
  · rintro ⟨q, hq, hk⟩
    induction qs with
    | nil => cases hq
    | cons p ps ih =>
      by_cases hp : Kills p
      · exact ⟨p.name, (judge_killed _ _).2 ⟨[], p, ps, rfl, rfl, hp, by simp⟩⟩
      · simp at hq
        rcases hq with rfl | hq
        · exact absurd hk hp
        · obtain ⟨n, hn⟩ := ih hq
          obtain ⟨pre, q', post, hps, hname, hq', hpre⟩ := (judge_killed ps n).1 hn
          refine ⟨n, (judge_killed _ _).2 ⟨p :: pre, q', post, by simp [hps], hname, hq', ?_⟩⟩
          intro x hx; simp at hx; rcases hx with rfl | hx
          · exact hp
          · exact hpre x hx

theorem kills_none (name : Nat) (r : Response V) : ¬ Kills ⟨name, none, r⟩ := by
  rintro ⟨e, as, he, -⟩; simp at he

theorem unsettled_none (name : Nat) (r : Response V) : ¬ Unsettled ⟨name, none, r⟩ := by
  rintro ⟨e, he, -⟩; simp at he

theorem kills_skipped (name : Nat) (e : Option V) : ¬ Kills ⟨name, e, .skipped⟩ := by
  rintro ⟨e, as, -, hr, -⟩; simp at hr

theorem unsettled_skipped (name : Nat) (e : Option V) : ¬ Unsettled ⟨name, e, .skipped⟩ := by
  rintro ⟨e, -, hr | ⟨as, hr, -⟩⟩ <;> simp at hr

theorem judgeFrom_survived (u : Option Nat) (qs : List (Question V)) :
    judgeFrom u qs = .survived ↔ u = none ∧ ∀ q ∈ qs, ¬ Kills q ∧ ¬ Unsettled q := by
  induction qs generalizing u with
  | nil => cases u <;> simp [judgeFrom]
  | cons q qs ih =>
    rcases q with ⟨name, expected, response⟩
    cases expected with
    | none =>
      simp only [judgeFrom, ih, List.mem_cons, forall_eq_or_imp]
      constructor
      · rintro ⟨hu, h⟩
        exact ⟨hu, ⟨kills_none _ _, unsettled_none _ _⟩, h⟩
      · rintro ⟨hu, -, h⟩; exact ⟨hu, h⟩
    | some e =>
      cases response with
      | skipped =>
        simp only [judgeFrom, ih, List.mem_cons, forall_eq_or_imp]
        constructor
        · rintro ⟨hu, h⟩
          exact ⟨hu, ⟨kills_skipped _ _, unsettled_skipped _ _⟩, h⟩
        · rintro ⟨hu, -, h⟩; exact ⟨hu, h⟩
      | error =>
        simp only [judgeFrom, ih, List.mem_cons, forall_eq_or_imp]
        constructor
        · rintro ⟨hu, -⟩; cases u <;> simp at hu
        · rintro ⟨-, ⟨-, hn⟩, -⟩; exact absurd ⟨e, rfl, .inl rfl⟩ hn
      | answered as =>
        simp only [judgeFrom]
        by_cases hm : mismatches e as = true
        · simp only [hm, ite_true, List.mem_cons, forall_eq_or_imp]
          constructor
          · intro h; cases h
          · rintro ⟨-, ⟨hk, -⟩, -⟩; exact absurd ⟨e, as, rfl, rfl, hm⟩ hk
        · have hm' : mismatches e as = false := by simpa using hm
          simp only [hm', Bool.false_eq_true, ite_false, List.mem_cons, forall_eq_or_imp]
          have hk : ¬ Kills ⟨name, some e, .answered as⟩ := by
            rintro ⟨e', as', he, hr, h⟩; cases he; cases hr; exact hm h
          by_cases hs : unsettled as = true
          · simp only [hs, ite_true, ih]
            constructor
            · rintro ⟨hu, -⟩; cases u <;> simp at hu
            · rintro ⟨-, ⟨-, hn⟩, -⟩
              exact absurd ⟨e, rfl, .inr ⟨as, rfl, hm', hs⟩⟩ hn
          · simp only [hs, Bool.false_eq_true, ite_false, ih]
            constructor
            · rintro ⟨hu, h⟩
              refine ⟨hu, ⟨hk, ?_⟩, h⟩
              rintro ⟨e', he, hr | ⟨as', hr, -, hs'⟩⟩
              · cases hr
              · cases he; cases hr; exact hs hs'
            · rintro ⟨hu, -, h⟩; exact ⟨hu, h⟩

/-- A candidate survives exactly when no property kills it and every
property with an expectation is settled. -/
theorem judge_survived (qs : List (Question V)) :
    judge qs = .survived ↔ ∀ q ∈ qs, ¬ Kills q ∧ ¬ Unsettled q := by
  simp [judge, judgeFrom_survived]

/-- `judge` never calls a candidate invalid; only the type check does. -/
theorem judge_ne_invalid (qs : List (Question V)) : judge qs ≠ .invalid := by
  suffices ∀ u, judgeFrom u qs ≠ .invalid from this none
  induction qs with
  | nil => intro u; cases u <;> simp [judgeFrom]
  | cons q qs ih =>
    intro u
    rcases q with ⟨name, expected, response⟩
    cases expected with
    | none => exact ih u
    | some e =>
      cases response with
      | skipped => exact ih u
      | error => exact ih _
      | answered as =>
        simp only [judgeFrom]
        split
        · simp
        · split
          · exact ih _
          · exact ih u

/-! The totals and the score. -/

structure Totals where
  killed : Nat := 0
  survived : Nat := 0
  unknown : Nat := 0
  invalid : Nat := 0
  deriving DecidableEq, Repr

def Totals.add (t : Totals) : Outcome → Totals
  | .killed _ => { t with killed := t.killed + 1 }
  | .survived => { t with survived := t.survived + 1 }
  | .unknown _ => { t with unknown := t.unknown + 1 }
  | .invalid => { t with invalid := t.invalid + 1 }

def tally (os : List Outcome) : Totals := os.foldl Totals.add {}

/-- killed / (killed + survived), as the pair; none when nothing was judged. -/
def score (t : Totals) : Option (Nat × Nat) :=
  if t.killed + t.survived > 0 then some (t.killed, t.killed + t.survived) else none

def Totals.sum (t : Totals) : Nat := t.killed + t.survived + t.unknown + t.invalid

theorem foldl_sum (os : List Outcome) (t : Totals) :
    (os.foldl Totals.add t).sum = t.sum + os.length := by
  induction os generalizing t with
  | nil => simp
  | cons o os ih =>
    simp only [List.foldl_cons, ih, List.length_cons]
    cases o <;> simp [Totals.add, Totals.sum] <;> omega

/-- Every mutant is counted once. -/
theorem tally_sum (os : List Outcome) : (tally os).sum = os.length := by
  unfold tally; rw [foldl_sum]; simp [Totals.sum]

theorem score_bounds (t : Totals) (k j : Nat) (h : score t = some (k, j)) : k ≤ j ∧ 0 < j := by
  unfold score at h
  split at h
  · cases h; omega
  · cases h

theorem score_none (t : Totals) : score t = none ↔ t.killed + t.survived = 0 := by
  unfold score; split <;> simp <;> omega

/-- A full score means no mutant survived. -/
theorem score_full (t : Totals) (k j : Nat) (h : score t = some (k, j)) :
    k = j ↔ t.survived = 0 := by
  unfold score at h
  split at h
  · cases h; omega
  · cases h

def Undecided : Outcome → Prop
  | .unknown _ | .invalid => True
  | _ => False

theorem foldl_undecided (os : List Outcome) (t : Totals) (h : ∀ o ∈ os, Undecided o) :
    (os.foldl Totals.add t).killed = t.killed ∧ (os.foldl Totals.add t).survived = t.survived := by
  induction os generalizing t with
  | nil => simp
  | cons o os ih =>
    simp only [List.foldl_cons]
    have ⟨h1, h2⟩ := ih (t.add o) (fun x hx => h x (by simp [hx]))
    rw [h1, h2]
    have := h o (by simp)
    cases o <;> simp_all [Undecided, Totals.add]

/-- Unknown and invalid mutants do not move the score. -/
theorem score_ignores_undecided (os extra : List Outcome) (h : ∀ o ∈ extra, Undecided o) :
    score (tally (os ++ extra)) = score (tally os) := by
  have ⟨h1, h2⟩ := foldl_undecided extra (tally os) h
  simp only [tally, List.foldl_append] at h1 h2 ⊢
  simp [score, h1, h2]

end Mutate
