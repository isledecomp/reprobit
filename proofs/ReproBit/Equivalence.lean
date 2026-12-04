import ReproBit.Check
import ReproBit.Correspondence

/-!
Theorem 4: translation validation. `reprobit_check::equivalent` pairs a built
function's instructions with its reference's by index, checks that each
reference instruction is the built one renamed, and runs
`correspond::check`, which is `correspondOk`. The old program here is the
build and the new one the reference. When the check accepts, both functions
started from the same state end with every observed register equal, so a
function graded `equivalent` computes what its reference does although its
bytes differ.
-/

namespace ReproBit

variable {V : Type}

/-- When `correspondOk` accepts points that describe the paired functions,
every run of the build from the start that finishes is matched by a run of
the reference from the same state, finishing with equal observed registers. -/
theorem equivalent_sound {prog : Nat → Renamed Nat V} {obs identity entries : List Nat}
    {sites : List Site} (hsound : ∀ p, (prog p).Sound)
    (hm : ∀ p i, sites[p]? = some i → Models obs (prog p) i) (hne : sites ≠ [])
    (hok : correspondOk identity entries sites = true) :
    ∀ f (s t : Nat → V), runOld prog f 0 s = some t →
      ∃ t', runNew prog f 0 s = some t' ∧ ∀ r ∈ obs, t' r = t r := by
  obtain ⟨σ, hc, hent⟩ := correspondOk_sound hsound hm hne hok
  intro f s t h
  obtain ⟨hreach, hid⟩ := hent 0 (by simp)
  exact run_agrees hc f 0 s s t hreach (fun pr hpr => by rw [hid pr hpr]) h

end ReproBit
