import ReproBit.Check

/-!
A decidable checker for one renamed instruction, as `rename` in
`crates/reprobit-msvc-4x/src/rename.rs` grades it before and after encoding.
`renameOk` accepts when `esp` is neither renamed nor a target, every renamed
register is named by an operand, `rho` keeps the locations the instruction
uses apart, and the new form reads and writes exactly `rho` of the old
footprint. `renameOk_frame` proves that acceptance gives `Renamed.Sound`'s
`frameNew` for a new form that leaves alone what it does not write;
`renameOk_esp` and `renameOk_injective` give the rest of what it checks.
-/

namespace ReproBit

/-- `a` and `b` hold the same locations. -/
def sameSet (a b : List Nat) : Bool :=
  a.all (fun x => decide (x ∈ b)) && b.all (fun x => decide (x ∈ a))

/-- `rho` keeps the locations in `used` apart. -/
def apart (rho : List (Nat × Nat)) (used : List Nat) : Bool :=
  used.all fun a => used.all fun b => renOf rho a != renOf rho b || a == b

/-- The rename check on one instruction: `rho` against the old footprint and
the operands' registers, then the new footprint against `rho` of the old. -/
def renameOk (esp : Nat) (rho : List (Nat × Nat))
    (named reads writes newReads newWrites : List Nat) : Bool :=
  rho.all (fun pr => pr.1 != esp && pr.2 != esp && decide (pr.1 ∈ named)) &&
  apart rho (reads ++ writes ++ named) &&
  sameSet newReads (reads.map (renOf rho)) &&
  sameSet newWrites (writes.map (renOf rho))

variable {esp : Nat} {rho : List (Nat × Nat)} {named reads writes newReads newWrites : List Nat}

/-- An accepted rename leaves `esp` where it is and moves nothing onto it. -/
theorem renameOk_esp (h : renameOk esp rho named reads writes newReads newWrites = true)
    (x : Nat) : renOf rho x = esp ↔ x = esp := by
  simp only [renameOk, Bool.and_eq_true, List.all_eq_true, bne_iff_ne, ne_eq,
    decide_eq_true_eq] at h
  have hrho := h.1.1.1
  unfold renOf
  cases hf : rho.find? (·.1 == x) with
  | none => simp
  | some pr =>
    have hm := List.mem_of_find?_eq_some hf
    have hx : pr.1 = x := by simpa using List.find?_some hf
    simp only [Option.map_some, Option.getD_some]
    constructor
    · intro he; exact absurd he (hrho pr hm).1.2
    · intro he; exact absurd (hx.trans he) (hrho pr hm).1.1

/-- An accepted rename keeps the locations the instruction uses apart. -/
theorem renameOk_injective (h : renameOk esp rho named reads writes newReads newWrites = true)
    {a b : Nat} (ha : a ∈ reads ++ writes) (hb : b ∈ reads ++ writes)
    (he : renOf rho a = renOf rho b) : a = b := by
  simp only [renameOk, apart, Bool.and_eq_true, List.all_eq_true] at h
  have := h.1.1.2 a (List.mem_append_left _ ha) b (List.mem_append_left _ hb)
  simpa [he] using this

/-- `frameNew` from an accepted rename: a new form that leaves alone what it
does not write leaves alone every location no old write is renamed onto. -/
theorem renameOk_frame {V : Type}
    (h : renameOk esp rho named reads writes newReads newWrites = true)
    (execNew : (Nat → V) → (Nat → V))
    (hframe : ∀ s x, x ∉ newWrites → execNew s x = s x) :
    ∀ s x, (∀ w ∈ writes, x ≠ renOf rho w) → execNew s x = s x := by
  intro s x hx
  apply hframe
  intro hm
  simp only [renameOk, sameSet, Bool.and_eq_true, List.all_eq_true, decide_eq_true_eq] at h
  obtain ⟨w, hw, hxw⟩ := List.mem_map.1 (h.2.1 x hm)
  exact hx w hw hxw.symm

end ReproBit
