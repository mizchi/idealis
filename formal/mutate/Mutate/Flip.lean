/-
The comparison flip of `crates/idealis-check/src/mutate.rs`.

The formula keeps the shape of `idealis_model::Formula` that `flip` walks:
operands are abstracted to a `Nat` tag and the formulas they hold, in the
order `flip_expr` visits them (an `if` condition, a `select` predicate,
#370). `Mult`, `Empty` and `HasTag` are one `atom` holding the formulas of
their expression, and a quantifier holds those of its domain before its
body. `flip` returns the changed formula, or the index it has left once it
has passed every comparison, as the Rust code mutates `nth` and returns
whether it hit.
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
  | cmp (op : Cmp) (operands : Nat) (inside : List Formula)
  | ints (op : ICmp) (operands : Nat) (inside : List Formula)
  | not (inner : Formula)
  | quant (binder : Nat) (domain : List Formula) (inner : Formula)
  | and (parts : List Formula)
  | or (left right : Formula)
  | implies (left right : Formula)
  | atom (tag : Nat) (inside : List Formula)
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
  | .cmp c _ xs => .cmp c :: opsList xs
  | .ints c _ xs => .ints c :: opsList xs
  | .not f => ops f
  | .quant _ d f => opsList d ++ ops f
  | .and parts => opsList parts
  | .or l r | .implies l r => ops l ++ ops r
  | .atom _ xs => opsList xs

def opsList : List Formula → List Op
  | [] => []
  | f :: fs => ops f ++ opsList fs
end

mutual
/-- `flip` of mutate.rs: `.inr` the changed formula when the `n`th
comparison is in it, otherwise `.inl` what is left of `n`. -/
def flip : Formula → Nat → Sum Nat Formula
  | .cmp c x xs, n => if n = 0 then .inr (.cmp c.swap x xs) else
    match flipList xs (n - 1) with
    | .inr ys => .inr (.cmp c x ys)
    | .inl m => .inl m
  | .ints c x xs, n => if n = 0 then .inr (.ints c.swap x xs) else
    match flipList xs (n - 1) with
    | .inr ys => .inr (.ints c x ys)
    | .inl m => .inl m
  | .not f, n => match flip f n with
    | .inr g => .inr (.not g)
    | .inl m => .inl m
  | .quant b d f, n => match flipList d n with
    | .inr e => .inr (.quant b e f)
    | .inl m => match flip f m with
      | .inr g => .inr (.quant b d g)
      | .inl k => .inl k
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
  | .atom t xs, n => match flipList xs n with
    | .inr ys => .inr (.atom t ys)
    | .inl m => .inl m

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

/-- A comparison: the `0`th flip swaps its operator, a later one flips in the
formulas its operands hold, one place further on. -/
theorem flips_head (o : Op) (wrap : List Formula → Formula) (swapped : Formula)
    (xs : List Formula) (n : Nat)
    (hops : ∀ ys, ops (wrap ys) = o :: opsList ys) (hsw : ops swapped = o.swap :: opsList xs)
    (h0 : n = 0 → flip (wrap xs) n = .inr swapped)
    (hs : n ≠ 0 → flip (wrap xs) n = (match flipList xs (n - 1) with
      | .inr ys => .inr (wrap ys)
      | .inl m => .inl m))
    (ih : FlipsList xs (n - 1) (flipList xs (n - 1))) :
    Flips (wrap xs) n (flip (wrap xs) n) := by
  by_cases hn : n = 0
  · subst hn
    refine ⟨fun _ => ⟨swapped, h0 rfl, by rw [hops, hsw]; rfl⟩, fun h => ?_⟩
    rw [hops] at h; simp at h
  · rw [hs hn]
    constructor
    · intro h
      rw [hops] at h; simp at h
      obtain ⟨gs, hg, hg'⟩ := ih.hit (by omega)
      refine ⟨wrap gs, by rw [hg], ?_⟩
      rw [hops, hops, hg']
      obtain ⟨k, rfl⟩ : ∃ k, n = k + 1 := ⟨n - 1, by omega⟩
      rfl
    · intro h
      rw [hops] at h; simp at h
      rw [ih.miss (by omega)]
      simp [hops]; omega

/-- Formulas then one more, as a quantifier's domain and body. -/
theorem flips_listPair (d : List Formula) (f : Formula) (n : Nat)
    (wrap : List Formula → Formula → Formula)
    (hops : ∀ e g, ops (wrap e g) = opsList e ++ ops g)
    (ihd : FlipsList d n (flipList d n)) (ihf : ∀ m, Flips f m (flip f m)) :
    Flips (wrap d f) n (match flipList d n with
      | .inr e => .inr (wrap e f)
      | .inl m => match flip f m with
        | .inr g => .inr (wrap d g)
        | .inl k => .inl k) := by
  constructor
  · intro h
    rw [hops] at h
    by_cases hl : n < (opsList d).length
    · obtain ⟨e, he, he'⟩ := ihd.hit hl
      refine ⟨wrap e f, by rw [he], ?_⟩
      rw [hops, hops, he', swapAt_append_left _ _ _ hl]
    · rw [ihd.miss (by omega)]
      have hr : n - (opsList d).length < (ops f).length := by simp at h; omega
      obtain ⟨g, hg, hg'⟩ := (ihf _).hit hr
      refine ⟨wrap d g, by simp only [hg], ?_⟩
      rw [hops, hops, hg']
      have := swapAt_append_right (opsList d) (ops f) (n - (opsList d).length)
      rw [show (opsList d).length + (n - (opsList d).length) = n by omega] at this
      exact this.symm
  · intro h
    rw [hops] at h ⊢
    simp at h
    rw [ihd.miss (by omega)]
    simp only
    rw [(ihf _).miss (by omega)]
    simp; omega

mutual
theorem flip_spec : (f : Formula) → (n : Nat) → Flips f n (flip f n)
  | .cmp c x xs, n => by
    have ih := flipList_spec xs (n - 1)
    exact flips_head (.cmp c) (fun ys => .cmp c x ys) (.cmp c.swap x xs) xs n
      (fun _ => rfl) rfl (fun h => by subst h; simp [flip]) (fun h => by simp [flip, h]) ih
  | .ints c x xs, n => by
    have ih := flipList_spec xs (n - 1)
    exact flips_head (.ints c) (fun ys => .ints c x ys) (.ints c.swap x xs) xs n
      (fun _ => rfl) rfl (fun h => by subst h; simp [flip]) (fun h => by simp [flip, h]) ih
  | .not f, n => by
    simp only [flip]
    exact flips_wrap f n .not (fun _ => by simp [ops]) (by simp [ops]) (flip_spec f n)
  | .quant b d f, n => by
    simp only [flip]
    exact flips_listPair d f n (fun e g => .quant b e g) (fun _ _ => by simp [ops])
      (flipList_spec d n) (fun m => flip_spec f m)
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
  | .atom t xs, n => by
    have ih := flipList_spec xs n
    simp only [flip]
    constructor
    · intro h
      simp only [ops] at h
      obtain ⟨gs, hg, hg'⟩ := ih.hit h
      exact ⟨.atom t gs, by rw [hg], by simp [ops, hg']⟩
    · intro h; simp only [ops] at h ⊢; rw [ih.miss h]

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

/-- `flip_ne` for the formulas an expression holds, as `flip_expr` visits
them. -/
theorem flipList_ne (fs gs : List Formula) (n : Nat) (hn : n < (opsList fs).length)
    (h : flipList fs n = .inr gs) : gs ≠ fs := by
  intro heq
  obtain ⟨gs', hg', hops⟩ := (flipList_spec fs n).hit hn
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
