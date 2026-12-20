/-
The comparison flip of `crates/idealis-check/src/mutate.rs`.

The formula keeps the shape of `idealis_model::Formula` that `flip` walks:
operands are abstracted to a `Nat` tag, and the four variants that hold no
comparison flip `flip` leaves alone are one `atom`. `flip` returns the
changed formula, or the index it has left once it has passed every
comparison, as the Rust code mutates `nth` and returns whether it hit.
-/
set_option autoImplicit false
set_option warningAsError true

namespace Mutate

inductive Cmp where
  | inn | notIn | eq | ne
  deriving DecidableEq, Repr

inductive ICmp where
  | lt | le | gt | ge | eq | ne
  deriving DecidableEq, Repr

def Cmp.swap : Cmp → Cmp
  | .inn => .notIn | .notIn => .inn | .eq => .ne | .ne => .eq

def ICmp.swap : ICmp → ICmp
  | .lt => .le | .le => .lt | .gt => .ge | .ge => .gt | .eq => .ne | .ne => .eq

theorem Cmp.swap_swap (c : Cmp) : c.swap.swap = c := by cases c <;> rfl
theorem ICmp.swap_swap (c : ICmp) : c.swap.swap = c := by cases c <;> rfl
theorem Cmp.swap_ne (c : Cmp) : c.swap ≠ c := by cases c <;> decide
theorem ICmp.swap_ne (c : ICmp) : c.swap ≠ c := by cases c <;> decide

inductive Formula where
  | cmp (op : Cmp) (operands : Nat)
  | ints (op : ICmp) (operands : Nat)
  | not (inner : Formula)
  | quant (binder : Nat) (inner : Formula)
  | and (parts : List Formula)
  | or (left right : Formula)
  | implies (left right : Formula)
  | atom (tag : Nat)
  deriving Repr

/-- A comparison operator, in the order `flip` counts them. -/
inductive Op where
  | cmp (op : Cmp)
  | ints (op : ICmp)
  deriving DecidableEq, Repr

def Op.swap : Op → Op
  | .cmp c => .cmp c.swap
  | .ints c => .ints c.swap

theorem Op.swap_ne (o : Op) : o.swap ≠ o := by
  cases o <;> simp [Op.swap, Cmp.swap_ne, ICmp.swap_ne]

mutual
/-- The comparisons of a formula in preorder. -/
def ops : Formula → List Op
  | .cmp c _ => [.cmp c]
  | .ints c _ => [.ints c]
  | .not f | .quant _ f => ops f
  | .and parts => opsList parts
  | .or l r | .implies l r => ops l ++ ops r
  | .atom _ => []

def opsList : List Formula → List Op
  | [] => []
  | f :: fs => ops f ++ opsList fs
end

mutual
/-- `flip` of mutate.rs: `.inr` the changed formula when the `n`th
comparison is in it, otherwise `.inl` what is left of `n`. -/
def flip : Formula → Nat → Sum Nat Formula
  | .cmp c x, n => if n = 0 then .inr (.cmp c.swap x) else .inl (n - 1)
  | .ints c x, n => if n = 0 then .inr (.ints c.swap x) else .inl (n - 1)
  | .not f, n => match flip f n with
    | .inr g => .inr (.not g)
    | .inl m => .inl m
  | .quant b f, n => match flip f n with
    | .inr g => .inr (.quant b g)
    | .inl m => .inl m
  | .and parts, n => match flipList parts n with
    | .inr gs => .inr (.and gs)
    | .inl m => .inl m
  | .or l r, n => match flip l n with
    | .inr g => .inr (.or g r)
    | .inl m => match flip r m with
      | .inr g => .inr (.or l g)
      | .inl k => .inl k
  | .implies l r, n => match flip l n with
    | .inr g => .inr (.implies g r)
    | .inl m => match flip r m with
      | .inr g => .inr (.implies l g)
      | .inl k => .inl k
  | .atom _, n => .inl n

/-- `parts.iter_mut().any(|part| flip(part, nth))`. -/
def flipList : List Formula → Nat → Sum Nat (List Formula)
  | [], n => .inl n
  | f :: fs, n => match flip f n with
    | .inr g => .inr (g :: fs)
    | .inl m => match flipList fs m with
      | .inr gs => .inr (f :: gs)
      | .inl k => .inl k
end

/-- The comparisons of a formula: the `ops` after the `n`th swapped. -/
def swapAt : List Op → Nat → List Op
  | [], _ => []
  | o :: os, 0 => o.swap :: os
  | o :: os, n + 1 => o :: swapAt os n

theorem swapAt_length (os : List Op) (n : Nat) : (swapAt os n).length = os.length := by
  induction os generalizing n with
  | nil => rfl
  | cons o os ih => cases n <;> simp [swapAt, ih]

theorem swapAt_append_left (xs ys : List Op) (n : Nat) (h : n < xs.length) :
    swapAt (xs ++ ys) n = swapAt xs n ++ ys := by
  induction xs generalizing n with
  | nil => simp at h
  | cons x xs ih =>
    cases n with
    | zero => rfl
    | succ n => simp [swapAt, ih n (by simpa using h)]

theorem swapAt_append_right (xs ys : List Op) (n : Nat) :
    swapAt (xs ++ ys) (xs.length + n) = xs ++ swapAt ys n := by
  induction xs with
  | nil => simp
  | cons x xs ih =>
    have : (x :: xs).length + n = (xs.length + n) + 1 := by simp; omega
    rw [this]; simp [swapAt, ih]

/-- Swapping at two places gives two lists, as no operator is its own swap. -/
theorem swapAt_inj (os : List Op) (n m : Nat) (hn : n < os.length) (hm : m < os.length)
    (h : swapAt os n = swapAt os m) : n = m := by
  induction os generalizing n m with
  | nil => simp at hn
  | cons o os ih =>
    cases n <;> cases m
    · rfl
    · simp [swapAt] at h; exact absurd h.1 (Op.swap_ne o)
    · simp [swapAt] at h; exact absurd h.1.symm (Op.swap_ne o)
    · simp [swapAt] at h
      have := ih _ _ (by simp at hn; omega) (by simp at hm; omega) h
      omega

/-- What `flip` does, all at once: below the number of comparisons it swaps
the `n`th of them and keeps the rest; at or above, it changes nothing and
counts past them all. -/
structure Flips (f : Formula) (n : Nat) (r : Sum Nat Formula) : Prop where
  hit : n < (ops f).length → ∃ g, r = .inr g ∧ ops g = swapAt (ops f) n
  miss : (ops f).length ≤ n → r = .inl (n - (ops f).length)

structure FlipsList (fs : List Formula) (n : Nat) (r : Sum Nat (List Formula)) : Prop where
  hit : n < (opsList fs).length → ∃ gs, r = .inr gs ∧ opsList gs = swapAt (opsList fs) n
  miss : (opsList fs).length ≤ n → r = .inl (n - (opsList fs).length)

theorem flips_wrap (f : Formula) (n : Nat) (wrap : Formula → Formula)
    (hops : ∀ g, ops (wrap g) = ops g) (hf : ops (wrap f) = ops f)
    (ih : Flips f n (flip f n)) :
    Flips (wrap f) n (match flip f n with | .inr g => .inr (wrap g) | .inl m => .inl m) := by
  constructor
  · intro h
    rw [hf] at h
    obtain ⟨g, hg, hops'⟩ := ih.hit h
    exact ⟨wrap g, by rw [hg], by rw [hops, hops', hf]⟩
  · intro h; rw [hf] at h ⊢; rw [ih.miss h]

theorem flips_pair (l r : Formula) (n : Nat) (wrap : Formula → Formula → Formula)
    (hops : ∀ a b, ops (wrap a b) = ops a ++ ops b)
    (ihl : Flips l n (flip l n)) (ihr : ∀ m, Flips r m (flip r m)) :
    Flips (wrap l r) n (match flip l n with
      | .inr g => .inr (wrap g r)
      | .inl m => match flip r m with
        | .inr g => .inr (wrap l g)
        | .inl k => .inl k) := by
  constructor
  · intro h
    rw [hops] at h
    by_cases hl : n < (ops l).length
    · obtain ⟨g, hg, hg'⟩ := ihl.hit hl
      refine ⟨wrap g r, by rw [hg], ?_⟩
      rw [hops, hops, hg', swapAt_append_left _ _ _ hl]
    · have hl' : (ops l).length ≤ n := by omega
      rw [ihl.miss hl']
      have hr : n - (ops l).length < (ops r).length := by simp at h; omega
      obtain ⟨g, hg, hg'⟩ := (ihr _).hit hr
      refine ⟨wrap l g, by simp only [hg], ?_⟩
      rw [hops, hops, hg']
      have := swapAt_append_right (ops l) (ops r) (n - (ops l).length)
      rw [show (ops l).length + (n - (ops l).length) = n by omega] at this
      exact this.symm
  · intro h
    rw [hops] at h ⊢
    simp at h
    rw [ihl.miss (by omega)]
    simp only
    rw [(ihr _).miss (by omega)]
    simp; omega

mutual
theorem flip_spec : (f : Formula) → (n : Nat) → Flips f n (flip f n)
  | .cmp c x, n => by
    constructor
    · intro h; simp [ops] at h; subst h
      exact ⟨.cmp c.swap x, by simp [flip], by simp [ops, swapAt, Op.swap]⟩
    · intro h; simp [ops] at h; simp [flip, ops]; omega
  | .ints c x, n => by
    constructor
    · intro h; simp [ops] at h; subst h
      exact ⟨.ints c.swap x, by simp [flip], by simp [ops, swapAt, Op.swap]⟩
    · intro h; simp [ops] at h; simp [flip, ops]; omega
  | .not f, n => by
    simp only [flip]
    exact flips_wrap f n .not (fun _ => by simp [ops]) (by simp [ops]) (flip_spec f n)
  | .quant b f, n => by
    simp only [flip]
    exact flips_wrap f n (.quant b) (fun _ => by simp [ops]) (by simp [ops]) (flip_spec f n)
  | .and parts, n => by
    have ih := flipList_spec parts n
    simp only [flip]
    constructor
    · intro h
      simp only [ops] at h
      obtain ⟨gs, hg, hg'⟩ := ih.hit h
      exact ⟨.and gs, by rw [hg], by simp [ops, hg']⟩
    · intro h; simp only [ops] at h ⊢; rw [ih.miss h]
  | .or l r, n => by
    simp only [flip]
    exact flips_pair l r n .or (fun _ _ => by simp [ops]) (flip_spec l n) (fun m => flip_spec r m)
  | .implies l r, n => by
    simp only [flip]
    exact flips_pair l r n .implies (fun _ _ => by simp [ops]) (flip_spec l n)
      (fun m => flip_spec r m)
  | .atom t, n => by
    constructor
    · intro h; simp [ops] at h
    · intro _; simp [flip, ops]

theorem flipList_spec : (fs : List Formula) → (n : Nat) → FlipsList fs n (flipList fs n)
  | [], n => by
    constructor
    · intro h; simp [opsList] at h
    · intro _; simp [flipList, opsList]
  | f :: fs, n => by
    have ihf := flip_spec f n
    simp only [flipList]
    constructor
    · intro h
      by_cases hl : n < (ops f).length
      · obtain ⟨g, hg, hg'⟩ := ihf.hit hl
        refine ⟨g :: fs, by rw [hg], ?_⟩
        simp only [opsList]; rw [hg', swapAt_append_left _ _ _ hl]
      · rw [ihf.miss (by omega)]
        have ihr := flipList_spec fs (n - (ops f).length)
        have hr : n - (ops f).length < (opsList fs).length := by
          simp [opsList] at h; omega
        obtain ⟨gs, hg, hg'⟩ := ihr.hit hr
        refine ⟨f :: gs, by simp only [hg], ?_⟩
        simp only [opsList]; rw [hg']
        have := swapAt_append_right (ops f) (opsList fs) (n - (ops f).length)
        rw [show (ops f).length + (n - (ops f).length) = n by omega] at this
        exact this.symm
    · intro h
      simp [opsList] at h
      rw [ihf.miss (by omega)]
      have ihr := flipList_spec fs (n - (ops f).length)
      simp only
      rw [ihr.miss (by omega)]
      simp [opsList]; omega
end

/-- `comparisons` of mutate.rs probes `flip` with 0, 1, … until it misses:
it hits exactly below the number of comparisons, so the probe stops there. -/
theorem flip_hits_iff (f : Formula) (n : Nat) :
    (∃ g, flip f n = .inr g) ↔ n < (ops f).length := by
  constructor
  · rintro ⟨g, hg⟩
    apply Classical.byContradiction
    intro h
    rw [(flip_spec f n).miss (by omega)] at hg
    cases hg
  · intro h
    obtain ⟨g, hg, _⟩ := (flip_spec f n).hit h
    exact ⟨g, hg⟩

/-- A compare mutant keeps the number of comparisons. -/
theorem flip_length (f g : Formula) (n : Nat) (h : flip f n = .inr g) :
    (ops g).length = (ops f).length := by
  have hn := (flip_hits_iff f n).1 ⟨g, h⟩
  obtain ⟨g', hg', hops⟩ := (flip_spec f n).hit hn
  rw [h] at hg'; cases hg'
  rw [hops, swapAt_length]

/-- Swapping a present operator changes the list. -/
theorem swapAt_ne (os : List Op) (n : Nat) (h : n < os.length) : swapAt os n ≠ os := by
  induction os generalizing n with
  | nil => simp at h
  | cons o os ih =>
    cases n with
    | zero => simp [swapAt]; exact Op.swap_ne o
    | succ n => simp [swapAt]; exact ih n (by simp at h; omega)

/-- A compare mutant is never the formula it came from. -/
theorem flip_ne (f g : Formula) (n : Nat) (h : flip f n = .inr g) : g ≠ f := by
  intro heq
  have hn := (flip_hits_iff f n).1 ⟨g, h⟩
  obtain ⟨g', hg', hops⟩ := (flip_spec f n).hit hn
  rw [h] at hg'; cases hg'
  subst heq
  exact swapAt_ne _ _ hn hops.symm

/-- The compare mutants of one formula are pairwise different. -/
theorem flip_inj (f g : Formula) (n m : Nat) (hn : flip f n = .inr g) (hm : flip f m = .inr g) :
    n = m := by
  have hn' := (flip_hits_iff f n).1 ⟨g, hn⟩
  have hm' := (flip_hits_iff f m).1 ⟨g, hm⟩
  obtain ⟨g₁, h₁, o₁⟩ := (flip_spec f n).hit hn'
  obtain ⟨g₂, h₂, o₂⟩ := (flip_spec f m).hit hm'
  rw [hn] at h₁; rw [hm] at h₂; cases h₁; cases h₂
  exact swapAt_inj _ _ _ hn' hm' (o₁.symm.trans o₂)

end Mutate
