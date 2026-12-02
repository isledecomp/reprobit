# Accept

A change to a compile step, such as a prelude or a flag, recompiles every function in the
step's unit, not only the one it was found for. `--accept` on `rbit grind` and `rbit flags`
therefore rebuilds the unit with the change and saves it only when no function that matched
before stops matching, so an accepted match never costs another one silently.

## ACCEPT-1 An Accept Rebuilds Its Unit

`--accept` compiles the step with the change, grades every function its reference object defines, and saves the change only when each function that matched before still matches, reporting `accepted` true and an empty `regressed`.

Given a step whose `_f` matches only with `-O2`, whose `_g` matches either way, and whose `_h` matches neither way
When `rbit flags --step compile.main --symbol _f --flag -O2 --accept` runs
Then it exits 0 with `accepted` true and `regressed` empty, the step's `args` hold `-O2`, and the next sweep finds `_f` already matching

Given the same step, where any prelude has the effect of `-O2`
When `rbit grind --step compile.main --symbol _f --family forward --accept` runs
Then it exits 0 with `accepted` true and `regressed` empty, and the step holds a prelude

## ACCEPT-2 An Accept That Breaks Another Function Is Refused

When the rebuilt unit loses a function that matched before, the accept saves nothing and exits 1 with `accepted` false and `regressed` naming each lost function.

Given a step whose `_f` matches only with `-O2`, and whose `_g` matches only without it
When `rbit flags --step compile.main --symbol _f --flag -O2 --accept` runs
Then it exits 1 with `found` `{"add": "-O2"}`, `accepted` false and `regressed` `["_g"]`
And `reprobit.toml` is unchanged

Given the same step, where any prelude has the effect of `-O2`
When `rbit grind --step compile.main --symbol _f --family forward --accept` runs
Then it exits 1 with `accepted` false and `regressed` `["_g"]`, and `reprobit.toml` is unchanged
