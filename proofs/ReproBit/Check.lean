import ReproBit.Correspondence

/-!
A decidable checker for Theorem 3. `correspondOk` computes `σ` over concrete
points as `correspond::check` does, as the greatest fixpoint from identity
pairs at the entries, met by intersection at joins, then checks reads, edges
and exits. `correspondOk_sound` proves that its acceptance gives `Checked`
for every program the points describe, with identity pairs at each entry, so
`run_agrees` and `rename_sound` apply.
-/

namespace ReproBit

/-- Pairs `(n, o)`: the new program's location `n` holds the old one's `o`. -/
abbrev Pairs := List (Nat × Nat)

/-- `x` under `rho`, a list of `(from, to)`; every other location maps to itself. -/
def renOf (rho : List (Nat × Nat)) (x : Nat) : Nat := ((rho.find? (·.1 == x)).map (·.2)).getD x

/-- One point as `correspond::check` sees it, locations numbered. -/
structure Site where
  /-- Locations the old instruction reads. -/
  reads : List Nat
  /-- Locations the old instruction writes. -/
  writes : List Nat
  /-- Writes whose values both forms agree on. -/
  kept : List Nat
  /-- Renamed registers, as `(from, to)`; every other location maps to itself. -/
  rho : List (Nat × Nat)
  /-- Successor points. -/
  next : List Nat
  /-- Registers that must hold their old values when control leaves here. -/
  exit : List Nat

namespace Site

/-- `rho` as a function. -/
def ren (i : Site) (x : Nat) : Nat := renOf i.rho x

/-- Lean `Post` as a list: the pairs neither side of a write touches, then the
kept writes. -/
def post (i : Site) (σ : Pairs) : Pairs :=
  σ.filter (fun pr => i.writes.all (fun w => pr.1 != i.ren w && pr.2 != w)) ++
    i.kept.map (fun w => (i.ren w, w))

end Site

/-- `σ` at each point, `none` where no entry reaches yet. -/
abbrev Table := List (Option Pairs)

/-- Meets `a` into what a point holds; `none` holds no constraint yet. -/
def meet : Option Pairs → Pairs → Option Pairs
  | none, a => some a
  | some o, a => some (o.filter (fun pr => decide (pr ∈ a)))

/-- One round: each point meets what it holds with `Post` of every reached
predecessor. -/
def step (sites : List Site) (σ : Table) : Table :=
  (List.range sites.length).map fun q =>
    (List.range sites.length).foldl (fun acc p =>
      match sites[p]?, σ[p]? with
      | some i, some (some cur) => if q ∈ i.next then meet acc (i.post cur) else acc
      | _, _ => acc) (σ[q]?).join

/-- The same points reached, holding the same sets of pairs. -/
def same (a b : Table) : Bool :=
  a.length == b.length && (a.zip b).all fun
    | (none, none) => true
    | (some x, some y) => x.all (fun pr => decide (pr ∈ y)) && y.all (fun pr => decide (pr ∈ x))
    | _ => false

/-- Rounds until nothing changes, within `fuel` rounds. -/
def solve (sites : List Site) : Nat → Table → Option Table
  | 0, _ => none
  | fuel + 1, σ =>
    let next := step sites σ
    if same σ next then some σ else solve sites fuel next

/-- The pairs `σ` gives point `p`, none where it reaches nothing. -/
def pairsAt (σ : Table) (p : Nat) : Pairs := ((σ[p]?).join).getD []

/-- Point `p` is reached. -/
def Reached (σ : Table) (p : Nat) : Prop := ∃ c, σ[p]? = some (some c)

/-- `o` reaches a point whose pairs satisfy `f`. -/
def holds (o : Option (Option Pairs)) (f : Pairs → Bool) : Bool :=
  match o with
  | some (some c) => f c
  | _ => false

theorem holds_eq_true {o : Option (Option Pairs)} {f : Pairs → Bool} :
    holds o f = true ↔ ∃ c, o = some (some c) ∧ f c = true := by
  rcases o with _ | _ | c <;> simp [holds]

/-- What the checker requires at a reached point `i` holding `cur`. -/
def okAt (sites : List Site) (σ : Table) (i : Site) (cur : Pairs) : Bool :=
  i.reads.all (fun r => decide ((i.ren r, r) ∈ cur)) &&
  i.exit.all (fun r => decide ((r, r) ∈ i.post cur)) &&
  i.next.all (fun q => decide (q < sites.length) &&
    holds σ[q]? (fun c => c.all (fun pr => decide (pr ∈ i.post cur))))

/-- `okAt` at every reached point. -/
def checks (sites : List Site) (σ : Table) : Bool :=
  (List.range sites.length).all fun p =>
    match sites[p]?, σ[p]? with
    | some i, some (some cur) => okAt sites σ i cur
    | _, _ => true

/-- Each entry is reached and holds only identity pairs. -/
def entriesOk (sites : List Site) (σ : Table) (entries : List Nat) : Bool :=
  entries.all fun e => decide (e < sites.length) && holds σ[e]? (fun c => c.all (fun pr => pr.1 == pr.2))

/-- `correspond::check`: identity pairs at the start and at each of `entries`,
the fixpoint, then the checks. No points is a pass. -/
def correspondOk (identity entries : List Nat) (sites : List Site) : Bool :=
  sites.isEmpty ||
    let start := (List.range sites.length).map fun q =>
      if q = 0 ∨ q ∈ entries then some (identity.map fun x => (x, x)) else none
    match solve sites 10000 start with
    | some σ => checks sites σ && entriesOk sites σ (0 :: entries)
    | none => false

variable {V : Type}

/-- `r` is the program point `i` describes, observing `obs` at an exit. -/
structure Models (obs : List Nat) (r : Renamed Nat V) (i : Site) : Prop where
  /-- Same reads. -/
  reads : r.reads = i.reads
  /-- Same writes. -/
  writes : r.writes = i.writes
  /-- Same kept writes. -/
  kept : r.kept = i.kept
  /-- Same renaming. -/
  rho : r.rho = i.ren
  /-- Every successor is listed. -/
  next : ∀ s q, r.nextOld s = some q → q ∈ i.next
  /-- At an exit, every observed register is one the point lists. -/
  exit : ∀ s, r.nextOld s = none → ∀ x ∈ obs, x ∈ i.exit

theorem post_of_mem {obs : List Nat} {r : Renamed Nat V} {i : Site} (hm : Models obs r i)
    {σ : Pairs} {n o : Nat} (h : (n, o) ∈ i.post σ) : Post r σ n o := by
  simp only [Site.post, List.mem_append, List.mem_filter, List.all_eq_true, List.mem_map,
    Prod.mk.injEq] at h
  rcases h with ⟨hσ, hw⟩ | ⟨w, hw, hn, ho⟩
  · refine Or.inl ⟨hσ, fun w hw' => ?_⟩
    rw [hm.writes] at hw'
    rw [hm.rho]
    simpa [Bool.and_eq_true, bne_iff_ne] using hw w hw'
  · exact Or.inr ⟨w, hm.kept ▸ hw, by rw [hm.rho, hn], ho.symm⟩

theorem okAt_of_checks {sites : List Site} {σ : Table} (hc : checks sites σ = true) {p : Nat}
    {i : Site} {cur : Pairs} (hi : sites[p]? = some i) (hσ : σ[p]? = some (some cur)) :
    okAt sites σ i cur = true := by
  have hp : p < sites.length := (List.getElem?_eq_some_iff.1 hi).1
  have := List.all_eq_true.1 hc p (List.mem_range.2 hp)
  simpa [hi, hσ] using this

/-- An accepted `σ` gives `Checked` for every program the points describe. -/
theorem checks_sound {prog : Nat → Renamed Nat V} {obs : List Nat} {sites : List Site}
    {σ : Table} (hsound : ∀ p, (prog p).Sound)
    (hm : ∀ p i, sites[p]? = some i → Models obs (prog p) i) (hc : checks sites σ = true) :
    Checked prog (pairsAt σ) obs (fun p => p < sites.length ∧ Reached σ p) := by
  have at_reached : ∀ p (hp : p < sites.length) cur, σ[p]? = some (some cur) →
      Models obs (prog p) sites[p] ∧ okAt sites σ sites[p] cur = true ∧ pairsAt σ p = cur :=
    fun p hp cur hσ =>
      ⟨hm p _ (List.getElem?_eq_getElem hp),
        okAt_of_checks hc (List.getElem?_eq_getElem hp) hσ, by simp [pairsAt, hσ]⟩
  refine ⟨hsound, ?_, ?_, ?_, ?_⟩
  · rintro p s q ⟨hp, cur, hσ⟩ hq
    obtain ⟨hmod, hok, -⟩ := at_reached p hp cur hσ
    simp only [okAt, Bool.and_eq_true, List.all_eq_true, decide_eq_true_eq] at hok
    obtain ⟨hlt, hmatch⟩ := hok.2 q (hmod.next s q hq)
    obtain ⟨c, hc, -⟩ := holds_eq_true.1 hmatch
    exact ⟨hlt, c, hc⟩
  · rintro p ⟨hp, cur, hσ⟩ r hr
    obtain ⟨hmod, hok, hat⟩ := at_reached p hp cur hσ
    simp only [okAt, Bool.and_eq_true, List.all_eq_true, decide_eq_true_eq] at hok
    rw [hat, hmod.rho]
    exact hok.1.1 r (hmod.reads ▸ hr)
  · rintro p ⟨hp, cur, hσ⟩ s q hq pr hpr
    obtain ⟨hmod, hok, hat⟩ := at_reached p hp cur hσ
    simp only [okAt, Bool.and_eq_true, List.all_eq_true, decide_eq_true_eq] at hok
    obtain ⟨-, hmatch⟩ := hok.2 q (hmod.next s q hq)
    obtain ⟨c, hc, hall⟩ := holds_eq_true.1 hmatch
    simp only [pairsAt, hc, Option.join_some, Option.getD_some] at hpr
    rw [hat]
    exact post_of_mem hmod (by simpa using List.all_eq_true.1 hall pr hpr)
  · rintro p ⟨hp, cur, hσ⟩ s hs r hr
    obtain ⟨hmod, hok, hat⟩ := at_reached p hp cur hσ
    simp only [okAt, Bool.and_eq_true, List.all_eq_true, decide_eq_true_eq] at hok
    rw [hat]
    exact post_of_mem hmod (hok.1.2 r (hmod.exit s hs r hr))

/-- `correspondOk` is sound: when it accepts, some `σ` gives `Checked` for every
program the points describe, and the start and each entry are reached with only
identity pairs, as `rename_sound` needs. -/
theorem correspondOk_sound {prog : Nat → Renamed Nat V} {obs identity entries : List Nat}
    {sites : List Site} (hsound : ∀ p, (prog p).Sound)
    (hm : ∀ p i, sites[p]? = some i → Models obs (prog p) i) (hne : sites ≠ [])
    (hok : correspondOk identity entries sites = true) :
    ∃ σ : Table, Checked prog (pairsAt σ) obs (fun p => p < sites.length ∧ Reached σ p) ∧
      ∀ e ∈ 0 :: entries, (e < sites.length ∧ Reached σ e) ∧
        ∀ pr ∈ pairsAt σ e, pr.1 = pr.2 := by
  simp only [correspondOk, Bool.or_eq_true, List.isEmpty_iff, hne, false_or] at hok
  split at hok
  · rename_i σ _
    simp only [Bool.and_eq_true] at hok
    refine ⟨σ, checks_sound hsound hm hok.1, fun e he => ?_⟩
    have := List.all_eq_true.1 hok.2 e he
    simp only [Bool.and_eq_true, decide_eq_true_eq] at this
    obtain ⟨hlt, hmatch⟩ := this
    obtain ⟨c, hc, hall⟩ := holds_eq_true.1 hmatch
    refine ⟨⟨hlt, c, hc⟩, fun pr hpr => ?_⟩
    simp only [pairsAt, hc, Option.join_some, Option.getD_some] at hpr
    simpa using List.all_eq_true.1 hall pr hpr
  · cases hok

end ReproBit
