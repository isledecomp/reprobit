# Worker Brief for a PS2 mwccps2 Project

This project rebuilds a PS2 executable byte for byte with Metrowerks `mwccps2`, as C++. A build counts only when `rbit verify` reports every target matching. Read `MWCC-RULES.md` before you write a function; it maps assembly patterns to the C++ that produces them.

## Source Conventions

- Put game code in `src/<File>.cpp`, named by the executable's `__FILE__` strings where it has them. Keep functions in address order.
- Start a source with its compiler overrides in the first four lines. Without them the step's compiler and flags apply.
  - `// COMPILER: <catalog id>` names another compiler package for the whole file.
  - `// FLAGS: <flags>` replaces the step's flags for the whole file, such as `// FLAGS: -str readonly`.
- Mark a function that matches with `// FUNCTION: 0xADDR MANGLED` on the line above it, where `MANGLED` is the symbol's CodeWarrior-mangled name.
- Mark a function that compiles but does not match with `// DRAFT: 0xADDR MANGLED` and a one-line note on what still differs. Count a draft as unmatched; never link it in place of original bytes.
- Keep scratch work, such as trial rewrites and comparison scripts, in `src/scratch/`. It stays out of git.
- Only game code is decompiled. Library and SDK code comes from the original objects.

## Loop for One Function

1. Run `rbit triage` and `rbit claim` for the next function, or `rbit claim <function>` for one you chose. The claim prints the reference assembly, callers and earlier attempts.
2. Write the function in its source file as a `// DRAFT:`, using the declarations and types the assembly implies.
3. Run `rbit submit` on the claim, or `rbit build` then `rbit score`, to get the verdict: `exact`, `reloc`, `near`, `different`, `missing` or `error`.
4. On `near`, read `rbit diff` and apply `MWCC-RULES.md`: the pattern of the first differing instruction names the C++ spelling to try. Change one thing, then compare again.
5. Stuck on a near miss, try `rbit flags` for a flag sweep, `rbit permute` for a statement permutation, and `rbit grind` for declaration preludes. Each reports a change only when it rebuilds to the reference bytes.
6. On `exact`, change `// DRAFT:` to `// FUNCTION:`. After you edit a header, recheck every `// FUNCTION:` that includes it.
7. Run `rbit verify` before you hand work back. It is the only call that certifies a match.

## Rules of Work

- Fix the cause in the C++; do not add inline assembly to make bytes match, except where `MWCC-RULES.md` names it.
- Give each type, member and parameter the type the assembly shows (`bool`, `unsigned char`, `float`); a wrong type shifts registers and instructions.
- Take literal text from the reference's strings, not from memory.
- Commands that read stdin without a file list wait forever; pass `< /dev/null`.
