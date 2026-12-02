import ReproBit

open ReproBit

/-- The numbers in a comma-separated list; `none` when an item is not a number. -/
def numbers (text : String) : Option (List Nat) :=
  ((text.splitOn ",").filter (· ≠ "")).mapM String.toNat?

/-- The verdict a case line records: `1` accepted, `0` refused. -/
def verdict : String → Option Bool
  | "1" => some true
  | "0" => some false
  | _ => none

/-- The items of a `;`-separated list, each read by `parse`. -/
def items {α : Type} (text : String) (parse : String → Option α) : Option (List α) :=
  ((text.splitOn ";").filter (· ≠ "")).mapM parse

/-- Replays every case line of `proofs/Tests/<file>`: `grade` reads a line's fields after
its verdict and gives the Lean checker's verdict. Fails on an unreadable line, a verdict
that differs, or no cases. -/
def replay (file : String) (lines : List String) (grade : List String → Option Bool) :
    IO Bool := do
  let mut agree := !lines.isEmpty
  for (line, index) in lines.zipIdx do
    match line.splitOn " | " with
    | recorded :: fields =>
      match verdict recorded, grade fields with
      | some expected, some actual =>
        if actual != expected then
          IO.eprintln s!"{file}:{index + 1}: Lean says {actual}, Rust said {expected}: {line}"
          agree := false
      | _, _ =>
        IO.eprintln s!"{file}:{index + 1}: not a case: {line}"
        agree := false
    | [] => agree := false
  IO.println s!"{file}: {lines.length} cases"
  pure agree

/-- The lines of `proofs/Tests/<file>`. -/
def caseLines (file : String) : IO (List String) := do
  pure (((← IO.FS.readFile s!"proofs/Tests/{file}").splitOn "\n").filter (· ≠ ""))

/-- A footprint written `reads/writes`. -/
def footprint (text : String) : Option (List Nat × List Nat) :=
  match text.splitOn "/" with
  | [reads, writes] => do pure ((← numbers reads), (← numbers writes))
  | _ => none

/-- PROOF-2: `reorderOk` on `<footprint>;… | <order>`. -/
def reorderCase : List String → Option Bool
  | [program, order] => do
    pure (reorderOk Prod.fst Prod.snd (← items program footprint) (← numbers order))
  | _ => none

/-- A rename pair written `from:to`. -/
def pair (text : String) : Option (Nat × Nat) :=
  match text.splitOn ":" with
  | [source, target] => do pure ((← source.toNat?), (← target.toNat?))
  | _ => none

/-- A point written `reads/writes/kept/rho/next/exit`. -/
def site (text : String) : Option Site :=
  match text.splitOn "/" with
  | [reads, writes, kept, rho, next, exit] => do
    pure {
      reads := ← numbers reads, writes := ← numbers writes, kept := ← numbers kept,
      rho := ← ((rho.splitOn ",").filter (· ≠ "")).mapM pair,
      next := ← numbers next, exit := ← numbers exit }
  | _ => none

/-- PROOF-3: `correspondOk` on `<entries> | <site>;…`, from the file's `identity` line. -/
def correspondCase (identity : List Nat) : List String → Option Bool
  | [entries, sites] => do
    pure (correspondOk identity (← numbers entries) (← items sites site))
  | _ => none

/-- PROOF-3: the cases after `correspond.cases`'s `identity` line. -/
def correspondCases : IO Bool := do
  match ← caseLines "correspond.cases" with
  | header :: lines =>
    match header.splitOn " | " with
    | ["identity", list] =>
      match numbers list with
      | some identity => replay "correspond.cases" lines (correspondCase identity)
      | none => pure false
    | _ => pure false
  | [] => pure false

/-- PROOF-4: `renameOk` on `<rho> | <named> | <reads>/<writes> | <new reads>/<new writes>`,
with `esp` from the file's `esp` line. -/
def renameCase (esp : Nat) : List String → Option Bool
  | [rho, named, old, new] => do
    let (reads, writes) ← footprint old
    let (newReads, newWrites) ← footprint new
    pure (renameOk esp (← ((rho.splitOn ",").filter (· ≠ "")).mapM pair) (← numbers named)
      reads writes newReads newWrites)
  | _ => none

/-- PROOF-4: the cases after `rename.cases`'s `esp` line. -/
def renameCases : IO Bool := do
  match ← caseLines "rename.cases" with
  | header :: lines =>
    match header.splitOn " | " with
    | ["esp", number] =>
      match number.toNat? with
      | some esp => replay "rename.cases" lines (renameCase esp)
      | none => pure false
    | _ => pure false
  | [] => pure false

/-- The test driver `lake test` runs; exits nonzero when a check fails. -/
def main : IO UInt32 := do
  let reorder ← replay "reorder.cases" (← caseLines "reorder.cases") reorderCase
  let correspond ← correspondCases
  let rename ← renameCases
  pure (if reorder && correspond && rename then 0 else 1)
