/-
`mutants` of `crates/idealis-check/src/mutate.rs`.

A model is its actions, what its behaviors return, its initial formulas,
and the rest (variables, properties, questions, expectations), which
`mutants` copies untouched. The Rust code keeps a result in every
alternative of its behavior. A value that all of them return changes in all
of them, so it is held once here; values that differ (#409) are a result
each.
Assignments keep only the assigned variable and the rows of it that the
step changes (`r[k] = e`, #422), as `update-drop` reads only those. A row in
the arm of a conditional is one with those at its position in the other
arms. An id names the action by its index, where the Rust id uses the
name. Validation keeps the names unique and keeps any of them from being
`init` (#372), the word the Rust ids of initial conditions use in its
place (`compare:init#i.n`), so the index stands for the name in both.
-/
import Mutate.Flip

set_option autoImplicit false
set_option warningAsError true

namespace Mutate

structure Action where
  guards : List Formula
  assigned : List Nat
  /-- `updated_rows`: the rows of an assigned relation that the step
  changes, each by its key and value, or none where the assignment is not of
  rows. -/
  rows : Nat → List Nat
  /-- `is_domain`: the guard `d in S` the type checker adds for a parameter
  `d: S`, which has no mutants (#370). -/
  fixed : Formula → Bool

/-- What a behavior returns (#395): the formulas its value holds, and the
variables it reads, with whether it reads them after the step (`x'`). -/
structure Result where
  inside : List Formula
  reads : List (Nat × Bool)
  /-- The variables the behavior assigns. -/
  assigned : List Nat
  /-- `lone T` or `set T`, which `none` has. -/
  optional : Bool
  /-- The value is `none`. -/
  none : Bool

structure Model (Rest : Type) where
  actions : List Action
  results : List Result
  init : List Formula
  rest : Rest

inductive Id where
  | guardDrop (action guard : Nat)
  | guardNegate (action guard : Nat)
  | compare (action guard nth : Nat)
  | updateDrop (action var : Nat)
  | updateDropRow (action var row : Nat)
  | actionDrop (action : Nat)
  | compareReturn (result nth : Nat)
  | returnDrop (result : Nat)
  | returnState (result var : Nat)
  | initDrop (index : Nat)
  | compareInit (index nth : Nat)
  deriving DecidableEq, Repr

/-- The formula with its `nth` comparison flipped, or unchanged past them. -/
def flipped (f : Formula) (nth : Nat) : Formula :=
  match flip f nth with
  | .inr g => g
  | .inl _ => f

/-- `flipped` for the formulas an expression holds. -/
def flippedList (fs : List Formula) (nth : Nat) : List Formula :=
  match flipList fs nth with
  | .inr gs => gs
  | .inl _ => fs

def setResult {R : Type} (m : Model R) (i : Nat) (r : Result) : Model R :=
  { m with results := m.results.set i r }

def setAction {R : Type} (m : Model R) (i : Nat) (a : Action) : Model R :=
  { m with actions := m.actions.set i a }

/-- `negates`: the formula is one comparison whose flip is its complement,
under any number of `not`, so flipping it is `guard-negate` again (#370). -/
def negates : Formula → Bool
  | .not f => negates f
  | .cmp _ _ _ => true
  | .ints c _ _ => c == .eq || c == .ne
  | _ => false

/-- The comparisons of a guard that get a `compare` mutant: all of them,
but the first when flipping it negates the guard (`first..comparisons`). -/
def compareNths (g : Formula) : List Nat :=
  (List.range (ops g).length).filter fun nth => !(nth == 0 && negates g)

theorem compareNths_lt (g : Formula) (nth : Nat) (h : nth ∈ compareNths g) :
    nth < (ops g).length := by
  simp only [compareNths, List.mem_filter, List.mem_range] at h; exact h.1

theorem compareNths_nodup (g : Formula) : (compareNths g).Nodup :=
  List.nodup_range.filter _

def guardMutants {R : Type} (m : Model R) (i : Nat) (a : Action) (j : Nat) (g : Formula) :
    List (Id × Model R) :=
  [(.guardDrop i j, setAction m i { a with guards := a.guards.eraseIdx j }),
   (.guardNegate i j, setAction m i { a with guards := a.guards.set j (.not g) })] ++
  (compareNths g).map fun nth =>
    (.compare i j nth, setAction m i { a with guards := a.guards.set j (flipped g nth) })

/-- The guards that get mutants, with their positions: all but the fixed. -/
def guardsOf (a : Action) : List (Formula × Nat) :=
  a.guards.zipIdx.filter fun (g, _) => !a.fixed g

theorem guardsOf_mem {a : Action} {p : Formula × Nat} (h : p ∈ guardsOf a) : p ∈ a.guards.zipIdx :=
  (List.mem_filter.1 h).1

/-- The rows with a mutant each. One alone is the whole update. -/
def rowsOf (a : Action) (v : Nat) : List Nat :=
  if 1 < (a.rows v).length then List.range (a.rows v).length else []

theorem rowsOf_lt {a : Action} {v k : Nat} (h : k ∈ rowsOf a v) : k < (a.rows v).length := by
  unfold rowsOf at h; split at h
  · exact List.mem_range.1 h
  · simp at h

theorem rowsOf_nodup (a : Action) (v : Nat) : (rowsOf a v).Nodup := by
  unfold rowsOf; split
  · exact List.nodup_range
  · simp

/-- `drop_updated_row`: the update without its row `k` of `v`. -/
def withoutRow (a : Action) (v k : Nat) : Action :=
  { a with rows := fun w => if w = v then (a.rows v).eraseIdx k else a.rows w }

/-- The other rows of the variable, and those of the others, stay. -/
theorem withoutRow_rows (a : Action) (v k w : Nat) :
    (withoutRow a v k).rows w = if w = v then (a.rows v).eraseIdx k else a.rows w := rfl

def updateMutants {R : Type} (m : Model R) (i : Nat) (a : Action) (v : Nat) :
    List (Id × Model R) :=
  (.updateDrop i v, setAction m i { a with assigned := a.assigned.filter (· != v) }) ::
  (rowsOf a v).map fun k => (.updateDropRow i v k, setAction m i (withoutRow a v k))

def actionMutants {R : Type} (m : Model R) (i : Nat) (a : Action) : List (Id × Model R) :=
  ((guardsOf a).flatMap fun (g, j) => guardMutants m i a j g) ++
  (a.assigned.flatMap fun v => updateMutants m i a v) ++
  [(.actionDrop i, { m with actions := m.actions.eraseIdx i })]

/-- `exchange_states`: reads `v` in the other state. -/
def exchanged (reads : List (Nat × Bool)) (v : Nat) : List (Nat × Bool) :=
  reads.map fun (x, after) => (x, if x = v then !after else after)

/-- The variables a result reads that have another value in the other
state. -/
def stateVars (r : Result) : List Nat :=
  r.assigned.filter fun v => r.reads.any (·.1 == v)

/-- A result that may be `none`, and is not. -/
def droppable (r : Result) : Bool := r.optional && !r.none

def resultMutants {R : Type} (m : Model R) (i : Nat) (r : Result) : List (Id × Model R) :=
  ((List.range (opsList r.inside).length).map fun nth =>
    (.compareReturn i nth, setResult m i { r with inside := flippedList r.inside nth })) ++
  (if droppable r then
    [(.returnDrop i, setResult m i { r with none := true })]
  else []) ++
  (stateVars r).map fun v =>
    (.returnState i v, setResult m i { r with reads := exchanged r.reads v })

def initMutants {R : Type} (m : Model R) (i : Nat) (f : Formula) : List (Id × Model R) :=
  (.initDrop i, { m with init := m.init.eraseIdx i }) ::
  (List.range (ops f).length).map fun nth =>
    (.compareInit i nth, { m with init := m.init.set i (flipped f nth) })

def mutants {R : Type} (m : Model R) : List (Id × Model R) :=
  (m.actions.zipIdx.flatMap fun (a, i) => actionMutants m i a) ++
  (m.results.zipIdx.flatMap fun (r, i) => resultMutants m i r) ++
  (m.init.zipIdx.flatMap fun (f, i) => initMutants m i f)

/-- What a mutant of a result is: the model with another result there. -/
inductive ResultChange (r : Result) : Result → Prop where
  | compare (nth : Nat) (h : nth < (opsList r.inside).length) :
      ResultChange r { r with inside := flippedList r.inside nth }
  | drop (h : droppable r) : ResultChange r { r with none := true }
  | state (v : Nat) (h : v ∈ stateVars r) :
      ResultChange r { r with reads := exchanged r.reads v }

theorem resultMutants_eq {R : Type} (m : Model R) (i : Nat) (r : Result) (p : Id × Model R)
    (h : p ∈ resultMutants m i r) : ∃ r', ResultChange r r' ∧ p.2 = setResult m i r' := by
  simp only [resultMutants, List.mem_append, List.mem_map, List.mem_range] at h
  rcases h with (⟨nth, hn, rfl⟩ | h) | ⟨v, hv, rfl⟩
  · exact ⟨_, .compare nth hn, rfl⟩
  · split at h
    · next hd => simp only [List.mem_singleton] at h; subst h; exact ⟨_, .drop hd, rfl⟩
    · simp at h
  · exact ⟨_, .state v hv, rfl⟩

/-! The properties are never mutated. -/

theorem mutants_keep_rest {R : Type} (m : Model R) (id : Id) (x : Model R)
    (h : (id, x) ∈ mutants m) : x.rest = m.rest := by
  simp only [mutants, List.mem_append, List.mem_flatMap] at h
  rcases h with (⟨⟨a, i⟩, _, h⟩ | ⟨⟨r, i⟩, _, h⟩) | ⟨⟨f, i⟩, _, h⟩
  · simp only [actionMutants, guardMutants, updateMutants, setAction, List.mem_append,
      List.mem_flatMap, List.mem_map, List.mem_cons, List.not_mem_nil, or_false,
      Prod.mk.injEq] at h
    rcases h with (⟨_, _, ((⟨-, rfl⟩ | ⟨-, rfl⟩) | ⟨_, _, -, rfl⟩)⟩ |
      ⟨_, _, (⟨-, rfl⟩ | ⟨_, _, -, rfl⟩)⟩) | ⟨-, rfl⟩ <;> rfl
  · obtain ⟨r', -, rfl⟩ := resultMutants_eq m i r (id, x) h
    rfl
  · simp only [initMutants, List.mem_cons, List.mem_map, List.mem_range, Prod.mk.injEq] at h
    rcases h with ⟨-, rfl⟩ | ⟨_, _, -, rfl⟩ <;> rfl

/-! The number of mutants. -/

def guardCount (g : Formula) : Nat := 2 + (compareNths g).length

/-- The mutants of the update of `v`: one, and one for each of several rows. -/
def updateCount (a : Action) (v : Nat) : Nat :=
  1 + if 1 < (a.rows v).length then (a.rows v).length else 0

theorem updateMutants_length {R : Type} (m : Model R) (i : Nat) (a : Action) (v : Nat) :
    (updateMutants m i a v).length = updateCount a v := by
  simp only [updateMutants, updateCount, rowsOf, List.length_cons, List.length_map]
  split <;> simp <;> omega

def actionCount (a : Action) : Nat :=
  (a.guards.map fun g => if a.fixed g then 0 else guardCount g).sum +
    (a.assigned.map (updateCount a)).sum + 1

def resultCount (r : Result) : Nat :=
  (opsList r.inside).length + (if droppable r then 1 else 0) + (stateVars r).length

def initCount (f : Formula) : Nat := 1 + (ops f).length

theorem flatMap_zipIdx_length {α β : Type} (xs : List α) (k : Nat) (f : α × Nat → List β)
    (c : α → Nat) (hf : ∀ x i, (f (x, i)).length = c x) :
    ((xs.zipIdx k).flatMap f).length = (xs.map c).sum := by
  induction xs generalizing k with
  | nil => rfl
  | cons x xs ih => simp [List.zipIdx_cons, List.length_flatMap, hf] at ih ⊢; rw [← ih (k + 1)]

theorem flatMap_filter_zipIdx_length {β : Type} (p : Formula → Bool) (xs : List Formula)
    (k : Nat) (f : Formula × Nat → List β) (c : Formula → Nat)
    (hf : ∀ x i, (f (x, i)).length = c x) :
    (((xs.zipIdx k).filter fun (g, _) => !p g).flatMap f).length =
      (xs.map fun g => if p g then 0 else c g).sum := by
  induction xs generalizing k with
  | nil => rfl
  | cons x xs ih =>
    simp only [List.zipIdx_cons, List.filter_cons, List.map_cons, List.sum_cons]
    by_cases hx : p x <;> simp [hx, ih, hf]

theorem flatMap_guardsOf_length {β : Type} (a : Action) (f : Formula × Nat → List β)
    (c : Formula → Nat) (hf : ∀ x i, (f (x, i)).length = c x) :
    ((guardsOf a).flatMap f).length =
      (a.guards.map fun g => if a.fixed g then 0 else c g).sum :=
  flatMap_filter_zipIdx_length a.fixed a.guards 0 f c hf

theorem mutants_length {R : Type} (m : Model R) :
    (mutants m).length = (m.actions.map actionCount).sum + (m.results.map resultCount).sum +
      (m.init.map initCount).sum := by
  simp only [mutants, List.length_append]
  rw [flatMap_zipIdx_length _ _ _ actionCount, flatMap_zipIdx_length _ _ _ resultCount,
    flatMap_zipIdx_length _ _ _ initCount]
  · intro f i; simp [initMutants, initCount]; omega
  · intro r i
    simp only [resultMutants, resultCount, List.length_append, List.length_map, List.length_range]
    split <;> simp
  · intro a i
    simp only [actionMutants, List.length_append, List.length_singleton, actionCount]
    rw [flatMap_guardsOf_length _ _ guardCount]
    · simp only [List.length_flatMap, updateMutants_length]
    intro g j; simp [guardMutants, guardCount]; omega


/-! Every mutant differs from the model. A survivor is then a change no
property notices, though it may still behave as the model does. -/

theorem not_ne (g : Formula) : Formula.not g ≠ g := by
  intro h; have := congrArg sizeOf h; simp at this

theorem set_ne {α : Type} (xs : List α) (i : Nat) (a b : α) (hi : xs[i]? = some a) (hb : b ≠ a) :
    xs.set i b ≠ xs := by
  intro h
  have := congrArg (·[i]?) h
  simp only [List.getElem?_set] at this
  have hlen : i < xs.length := by
    rcases Nat.lt_or_ge i xs.length with h | h
    · exact h
    · rw [List.getElem?_eq_none h] at hi; cases hi
  simp [hlen] at this
  rw [List.getElem?_eq_getElem hlen] at hi
  exact hb (this.trans (Option.some.inj hi))

theorem eraseIdx_ne {α : Type} (xs : List α) (i : Nat) (hi : i < xs.length) : xs.eraseIdx i ≠ xs := by
  intro h; have := congrArg List.length h; simp [List.length_eraseIdx, hi] at this; omega

theorem zipIdx_get {α : Type} (xs : List α) (a : α) (i : Nat) (h : (a, i) ∈ xs.zipIdx) :
    xs[i]? = some a := by
  rw [List.mem_zipIdx_iff_getElem?] at h; simpa using h

theorem setAction_ne {R : Type} (m : Model R) (i : Nat) (a b : Action)
    (hi : m.actions[i]? = some a) (hb : b ≠ a) : setAction m i b ≠ m := by
  intro h
  exact set_ne _ _ _ _ hi hb (congrArg Model.actions h)

theorem flipped_ne (g : Formula) (nth : Nat) (h : nth < (ops g).length) : flipped g nth ≠ g := by
  obtain ⟨g', hg, _⟩ := (flip_spec g nth).hit h
  simp only [flipped, hg]
  exact flip_ne g g' nth hg

theorem flippedList_ne (fs : List Formula) (nth : Nat) (h : nth < (opsList fs).length) :
    flippedList fs nth ≠ fs := by
  obtain ⟨gs, hg, _⟩ := (flipList_spec fs nth).hit h
  simp only [flippedList, hg]
  exact flipList_ne fs gs nth h hg

theorem exchanged_ne (reads : List (Nat × Bool)) (v : Nat) (h : reads.any (·.1 == v)) :
    exchanged reads v ≠ reads := by
  induction reads with
  | nil => simp at h
  | cons p ps ih =>
    obtain ⟨x, after⟩ := p
    intro e
    simp only [exchanged, List.map_cons, List.cons.injEq, Prod.mk.injEq, true_and] at e
    obtain ⟨here, there⟩ := e
    by_cases hx : x = v
    · simp [hx] at here
    · simp only [List.any_cons, Bool.or_eq_true, beq_iff_eq] at h
      exact ih (h.resolve_left hx) there

theorem resultChange_ne (r r' : Result) (h : ResultChange r r') : r' ≠ r := by
  intro e
  cases h with
  | compare nth hn => exact flippedList_ne _ _ hn (congrArg Result.inside e)
  | drop hd =>
    have := congrArg Result.none e
    simp only [droppable, Bool.and_eq_true, Bool.not_eq_true'] at hd
    simp [hd.2] at this
  | state v hv => exact exchanged_ne _ _ (List.mem_filter.1 hv).2 (congrArg Result.reads e)

theorem mutants_ne {R : Type} (m : Model R) (id : Id) (x : Model R)
    (h : (id, x) ∈ mutants m) : x ≠ m := by
  simp only [mutants, List.mem_append, List.mem_flatMap] at h
  rcases h with (⟨⟨a, i⟩, ha, h⟩ | ⟨⟨r, i⟩, hr, h⟩) | ⟨⟨f, i⟩, hf, h⟩
  · have hi := zipIdx_get _ _ _ ha
    simp only [actionMutants, guardMutants, updateMutants, List.mem_append, List.mem_flatMap,
      List.mem_map, List.mem_cons, List.not_mem_nil, or_false,
      Prod.mk.injEq] at h
    rcases h with (⟨⟨g, j⟩, hg, ((⟨-, rfl⟩ | ⟨-, rfl⟩) | ⟨nth, hnth, -, rfl⟩)⟩ |
      ⟨v, hv, (⟨-, rfl⟩ | ⟨k, hk, -, rfl⟩)⟩) | ⟨-, rfl⟩
    · have hj := zipIdx_get _ _ _ (guardsOf_mem hg)
      have hlen : j < a.guards.length := by
        rcases Nat.lt_or_ge j a.guards.length with h | h
        · exact h
        · rw [List.getElem?_eq_none h] at hj; cases hj
      apply setAction_ne _ _ _ _ hi
      intro e; exact eraseIdx_ne _ _ hlen (congrArg Action.guards e)
    · have hj := zipIdx_get _ _ _ (guardsOf_mem hg)
      apply setAction_ne _ _ _ _ hi
      intro e; exact set_ne _ _ _ _ hj (not_ne g) (congrArg Action.guards e)
    · have hj := zipIdx_get _ _ _ (guardsOf_mem hg)
      apply setAction_ne _ _ _ _ hi
      intro e; exact set_ne _ _ _ _ hj (flipped_ne g nth (compareNths_lt g nth hnth)) (congrArg Action.guards e)
    · apply setAction_ne _ _ _ _ hi
      intro e
      have hlt : (a.assigned.filter (· != v)).length < a.assigned.length := by
        apply List.length_filter_lt_length_iff_exists.2
        exact ⟨v, hv, by simp⟩
      have := congrArg (List.length ∘ Action.assigned) e
      simp only [Function.comp] at this
      omega
    · apply setAction_ne _ _ _ _ hi
      intro e
      have := congrFun (congrArg Action.rows e) v
      simp only [withoutRow_rows, ite_true] at this
      exact eraseIdx_ne _ _ (rowsOf_lt hk) this
    · intro e
      have hlen : i < m.actions.length := by
        rcases Nat.lt_or_ge i m.actions.length with h | h
        · exact h
        · rw [List.getElem?_eq_none h] at hi; cases hi
      exact eraseIdx_ne _ _ hlen (congrArg Model.actions e)
  · obtain ⟨r', hc, rfl⟩ := resultMutants_eq m i r (id, x) h
    intro e
    exact set_ne _ _ _ _ (zipIdx_get _ _ _ hr) (resultChange_ne r r' hc)
      (congrArg Model.results e)
  · have hi := zipIdx_get _ _ _ hf
    have hlen : i < m.init.length := by
      rcases Nat.lt_or_ge i m.init.length with h | h
      · exact h
      · rw [List.getElem?_eq_none h] at hi; cases hi
    simp only [initMutants, List.mem_cons, List.mem_map, List.mem_range, Prod.mk.injEq] at h
    rcases h with ⟨-, rfl⟩ | ⟨nth, hnth, -, rfl⟩
    · intro e; exact eraseIdx_ne _ _ hlen (congrArg Model.init e)
    · intro e; exact set_ne _ _ _ _ hi (flipped_ne f nth hnth) (congrArg Model.init e)


/-! The ids are unique, when no action assigns a variable twice, and the
variables a behavior assigns are listed once each. -/

def Id.action : Id → Option Nat
  | .guardDrop i _ | .guardNegate i _ | .compare i _ _ | .updateDrop i _ | .updateDropRow i _ _
  | .actionDrop i => some i
  | _ => none

def Id.result : Id → Option Nat
  | .compareReturn i _ | .returnDrop i | .returnState i _ => some i
  | _ => none

def Id.init : Id → Option Nat
  | .initDrop i | .compareInit i _ => some i
  | _ => none

def Id.guard : Id → Option Nat
  | .guardDrop _ j | .guardNegate _ j | .compare _ j _ => some j
  | _ => none

def Id.var : Id → Option Nat
  | .updateDrop _ v | .updateDropRow _ v _ => some v
  | _ => none

theorem pairwise_zipIdx {α : Type} (xs : List α) (k : Nat) (R : α × Nat → α × Nat → Prop)
    (h : ∀ a i b j, i ≠ j → R (a, i) (b, j)) : (xs.zipIdx k).Pairwise R := by
  induction xs generalizing k with
  | nil => simp
  | cons x xs ih =>
    simp only [List.zipIdx_cons, List.pairwise_cons]
    refine ⟨?_, ih (k + 1)⟩
    rintro ⟨b, j⟩ hb
    have := List.le_snd_of_mem_zipIdx hb
    exact h _ _ _ _ (by simp at this; omega)

theorem guard_ids {R : Type} (m : Model R) (i : Nat) (a : Action) (j : Nat) (g : Formula) :
    ∀ p ∈ guardMutants m i a j g, p.1.action = some i ∧ p.1.guard = some j := by
  intro p hp
  simp only [guardMutants, List.mem_append, List.mem_cons, List.mem_map, List.not_mem_nil,
    or_false] at hp
  rcases hp with (rfl | rfl) | ⟨_, _, rfl⟩ <;> simp [Id.action, Id.guard]

theorem update_ids {R : Type} (m : Model R) (i : Nat) (a : Action) (v : Nat) :
    ∀ p ∈ updateMutants m i a v, p.1.action = some i ∧ p.1.guard = none ∧ p.1.var = some v := by
  intro p hp
  simp only [updateMutants, List.mem_cons, List.mem_map] at hp
  rcases hp with rfl | ⟨_, _, rfl⟩ <;> simp [Id.action, Id.guard, Id.var]

theorem action_ids {R : Type} (m : Model R) (i : Nat) (a : Action) :
    ∀ p ∈ actionMutants m i a, p.1.action = some i := by
  intro p hp
  simp only [actionMutants, List.mem_append, List.mem_flatMap, List.mem_cons, List.not_mem_nil,
    or_false] at hp
  rcases hp with (⟨⟨g, j⟩, _, hp⟩ | ⟨v, _, hp⟩) | rfl
  · exact (guard_ids m i a j g p hp).1
  · exact (update_ids m i a v p hp).1
  · rfl

theorem result_ids {R : Type} (m : Model R) (i : Nat) (r : Result) :
    ∀ p ∈ resultMutants m i r, p.1.result = some i := by
  intro p hp
  simp only [resultMutants, List.mem_append, List.mem_map] at hp
  rcases hp with (⟨_, _, rfl⟩ | hp) | ⟨_, _, rfl⟩
  · rfl
  · split at hp
    · simp only [List.mem_singleton] at hp; subst hp; rfl
    · simp at hp
  · rfl

theorem init_ids {R : Type} (m : Model R) (i : Nat) (f : Formula) :
    ∀ p ∈ initMutants m i f, p.1.init = some i := by
  intro p hp
  simp only [initMutants, List.mem_cons, List.mem_map] at hp
  rcases hp with rfl | ⟨_, _, rfl⟩ <;> rfl

theorem guard_nodup {R : Type} (m : Model R) (i : Nat) (a : Action) (j : Nat) (g : Formula) :
    ((guardMutants m i a j g).map Prod.fst).Nodup := by
  simp only [guardMutants, List.map_append, List.map_cons, List.map_nil, List.map_map]
  apply List.pairwise_append.2
  refine ⟨by simp, ?_, ?_⟩
  · apply List.pairwise_map.2
    exact (compareNths_nodup g).imp (by intro x y h e; simp [Function.comp] at e; exact h e)
  · intro x hx y hy; simp at hx hy
    rcases hy with ⟨_, _, rfl⟩
    rcases hx with rfl | rfl <;> simp

theorem update_nodup {R : Type} (m : Model R) (i : Nat) (a : Action) (v : Nat) :
    ((updateMutants m i a v).map Prod.fst).Nodup := by
  simp only [updateMutants, List.map_cons, List.map_map]
  apply List.nodup_cons.2
  refine ⟨by simp, ?_⟩
  apply List.pairwise_map.2
  exact (rowsOf_nodup a v).imp (by intro x y h e; simp [Function.comp] at e; exact h e)

theorem action_nodup {R : Type} (m : Model R) (i : Nat) (a : Action) (ha : a.assigned.Nodup) :
    ((actionMutants m i a).map Prod.fst).Nodup := by
  simp only [actionMutants, List.map_append, List.map_flatMap, List.map_cons, List.map_nil]
  unfold List.Nodup
  rw [List.pairwise_append, List.pairwise_append]
  refine ⟨⟨?_, ?_, ?_⟩, by simp, ?_⟩
  · rw [List.pairwise_flatMap]
    refine ⟨fun ⟨g, j⟩ _ => guard_nodup m i a j g, ?_⟩
    apply List.Pairwise.filter
    apply pairwise_zipIdx
    intro g j g' j' hne x hx y hy e
    simp only [List.mem_map] at hx hy
    obtain ⟨p, hp, rfl⟩ := hx; obtain ⟨q, hq, rfl⟩ := hy
    have h1 := (guard_ids m i a j g p hp).2
    have h2 := (guard_ids m i a j' g' q hq).2
    rw [e] at h1; rw [h1] at h2; cases h2; exact hne rfl
  · rw [List.pairwise_flatMap]
    refine ⟨fun v _ => update_nodup m i a v, ha.imp ?_⟩
    intro v w hne x hx y hy e
    simp only [List.mem_map] at hx hy
    obtain ⟨p, hp, rfl⟩ := hx; obtain ⟨q, hq, rfl⟩ := hy
    have h1 := (update_ids m i a v p hp).2.2
    have h2 := (update_ids m i a w q hq).2.2
    rw [e] at h1; rw [h1] at h2; cases h2; exact hne rfl
  · intro x hx y hy e
    simp only [List.mem_flatMap, List.mem_map] at hx hy
    obtain ⟨⟨g, j⟩, _, p, hp, rfl⟩ := hx
    obtain ⟨v, _, q, hq, rfl⟩ := hy
    have h1 := (guard_ids m i a j g p hp).2
    have h2 := (update_ids m i a v q hq).2.1
    rw [e, h2] at h1; cases h1
  · intro x hx y hy e
    simp only [List.mem_append, List.mem_flatMap, List.mem_map] at hx
    simp at hy; subst hy
    rcases hx with ⟨⟨g, j⟩, _, p, hp, rfl⟩ | ⟨v, _, p, hp, rfl⟩
    · have := (guard_ids m i a j g p hp).2
      rw [e] at this; simp [Id.guard] at this
    · have := (update_ids m i a v p hp).2.2
      rw [e] at this; simp [Id.var] at this

theorem result_nodup {R : Type} (m : Model R) (i : Nat) (r : Result) (hr : r.assigned.Nodup) :
    ((resultMutants m i r).map Prod.fst).Nodup := by
  simp only [resultMutants, List.map_append, List.map_map]
  unfold List.Nodup
  rw [List.pairwise_append, List.pairwise_append]
  refine ⟨⟨?_, by split <;> simp, ?_⟩, ?_, ?_⟩
  · apply List.pairwise_map.2
    exact List.nodup_range.imp (by intro x y h e; simp [Function.comp] at e; exact h e)
  · intro x hx y hy
    split at hy <;> simp at hx hy
    obtain ⟨_, _, rfl⟩ := hx; subst hy; simp
  · apply List.pairwise_map.2
    exact (hr.filter _).imp (by intro x y h e; simp [Function.comp] at e; exact h e)
  · intro x hx y hy
    simp only [List.mem_append, List.mem_map] at hx hy
    obtain ⟨_, _, rfl⟩ := hy
    rcases hx with ⟨_, _, rfl⟩ | ⟨p, hp, rfl⟩
    · simp [Function.comp]
    · split at hp
      · simp only [List.mem_singleton] at hp; subst hp; simp [Function.comp]
      · simp at hp

theorem mutants_nodup {R : Type} (m : Model R) (h : ∀ a ∈ m.actions, a.assigned.Nodup)
    (hr : ∀ r ∈ m.results, r.assigned.Nodup) : ((mutants m).map Prod.fst).Nodup := by
  simp only [mutants, List.map_append, List.map_flatMap]
  unfold List.Nodup
  rw [List.pairwise_append, List.pairwise_append, List.pairwise_flatMap, List.pairwise_flatMap,
    List.pairwise_flatMap]
  refine ⟨⟨⟨?_, ?_⟩, ⟨?_, ?_⟩, ?_⟩, ⟨?_, ?_⟩, ?_⟩
  · rintro ⟨a, i⟩ ha
    exact action_nodup m i a (h a (List.mem_zipIdx' ha |>.2 ▸ List.getElem_mem _))
  · apply pairwise_zipIdx
    intro a i b j hne x hx y hy e
    simp only [List.mem_map] at hx hy
    obtain ⟨p, hp, rfl⟩ := hx; obtain ⟨q, hq, rfl⟩ := hy
    have h1 := action_ids m i a p hp; have h2 := action_ids m j b q hq
    rw [e, h2] at h1; cases h1; exact hne rfl
  · rintro ⟨r, i⟩ hi
    exact result_nodup m i r (hr r (List.mem_zipIdx' hi |>.2 ▸ List.getElem_mem _))
  · apply pairwise_zipIdx
    intro a i b j hne x hx y hy e
    simp only [List.mem_map] at hx hy
    obtain ⟨p, hp, rfl⟩ := hx; obtain ⟨q, hq, rfl⟩ := hy
    have h1 := result_ids m i a p hp; have h2 := result_ids m j b q hq
    rw [e, h2] at h1; cases h1; exact hne rfl
  · intro x hx y hy e
    simp only [List.mem_flatMap, List.mem_map] at hx hy
    obtain ⟨⟨a, i⟩, _, p, hp, rfl⟩ := hx
    obtain ⟨⟨r, j⟩, _, q, hq, rfl⟩ := hy
    have h1 := action_ids m i a p hp; have h2 := result_ids m j r q hq
    rw [e] at h1; cases hq' : q.1 <;> simp_all [Id.action, Id.result]
  · rintro ⟨f, i⟩ _
    simp only [initMutants, List.map_cons, List.map_map]
    apply List.nodup_cons.2
    refine ⟨by simp, ?_⟩
    apply List.pairwise_map.2
    exact List.nodup_range.imp (by intro x y h e; simp [Function.comp] at e; exact h e)
  · apply pairwise_zipIdx
    intro a i b j hne x hx y hy e
    simp only [List.mem_map] at hx hy
    obtain ⟨p, hp, rfl⟩ := hx; obtain ⟨q, hq, rfl⟩ := hy
    have h1 := init_ids m i a p hp; have h2 := init_ids m j b q hq
    rw [e, h2] at h1; cases h1; exact hne rfl
  · intro x hx y hy e
    simp only [List.mem_append, List.mem_flatMap, List.mem_map] at hx hy
    obtain ⟨⟨f, j⟩, _, q, hq, rfl⟩ := hy
    have h2 := init_ids m j f q hq
    rcases hx with ⟨⟨a, i⟩, _, p, hp, rfl⟩ | ⟨⟨r, i⟩, _, p, hp, rfl⟩
    · have h1 := action_ids m i a p hp
      rw [e] at h1; cases hq' : q.1 <;> simp_all [Id.action, Id.init]
    · have h1 := result_ids m i r p hp
      rw [e] at h1; cases hq' : q.1 <;> simp_all [Id.result, Id.init]

end Mutate
