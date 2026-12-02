import ReproBit

open ReproBit

/-- The locations one instruction reads, then the ones it writes. -/
abbrev Footprint := List Nat × List Nat

/-- The numbers in a comma-separated list; `none` when an item is not a number. -/
def numbers (text : String) : Option (List Nat) :=
  ((text.splitOn ",").filter (· ≠ "")).mapM String.toNat?

/-- A footprint written `reads/writes`. -/
def footprint (text : String) : Option Footprint :=
  match text.splitOn "/" with
  | [reads, writes] => do pure ((← numbers reads), (← numbers writes))
  | _ => none

/-- A line of `reorder.cases`, `<1|0> | <footprint>;… | <order>`: the verdict
`schedule::check` gave, the program and the order. -/
def parseCase (line : String) : Option (Bool × List Footprint × List Nat) :=
  match line.splitOn " | " with
  | [verdict, program, order] => do
    let expected ← match verdict with
      | "1" => some true
      | "0" => some false
      | _ => none
    let program ← ((program.splitOn ";").filter (· ≠ "")).mapM footprint
    pure (expected, program, ← numbers order)
  | _ => none

/-- PROOF-2: `reorderOk` gives each case the verdict `schedule::check` recorded. -/
def reorderCases : IO Bool := do
  let path := "proofs/Tests/reorder.cases"
  let lines := ((← IO.FS.readFile path).splitOn "\n").filter (· ≠ "")
  let mut agree := !lines.isEmpty
  for (line, index) in lines.zipIdx do
    match parseCase line with
    | none =>
      IO.eprintln s!"{path}:{index + 1}: not a case: {line}"
      agree := false
    | some (expected, program, order) =>
      let verdict := reorderOk Prod.fst Prod.snd program order
      if verdict != expected then
        IO.eprintln s!"{path}:{index + 1}: reorderOk says {verdict}, schedule::check said {expected}: {line}"
        agree := false
  IO.println s!"reorder: {lines.length} cases"
  pure agree

/-- The test driver `lake test` runs; exits nonzero when a check fails. -/
def main : IO UInt32 := do
  pure (if (← reorderCases) then 0 else 1)
