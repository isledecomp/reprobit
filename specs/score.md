# Score

A project-wide `rbit score` grades every unit that names a reference object. Long projects
keep thousands of matched functions, and a header edit or a neighbouring change can break one
silently, so the score remembers what matched and names what stopped matching.

## SCORE-1 Regressed functions are named

A project-wide score records each matched function in `reprobit.matched` and marks a recorded function that no longer matches as regressed.

Given a unit whose function `_kept` matched in an earlier project-wide score
When a later build changes `_kept` and `rbit score` runs again
Then `_kept` carries `regressed: true` and the summary counts 1 under `regressed`

## SCORE-2 The regression gate

`rbit score --regressions` fails only when a recorded function regressed.

Given a unit with one matched and one different function, scored once
When `rbit score --regressions` runs on the same build
Then it exits 0 though a function differs

Given the matched function then stops matching
When `rbit score --regressions` runs
Then it exits 1

## SCORE-3 Forgetting a regression

`rbit score --forget` drops each graded function that no longer matches from `reprobit.matched`.

Given a recorded function that regressed
When `rbit score --forget` runs and then `rbit score --regressions`
Then the second run exits 0 and counts 0 under `regressed`

## SCORE-4 Instruction distance

Each graded i386 or x86-64 function carries `distance`, a weighted count of the instruction edits that turn it into its reference, and `max_distance`, the distance of an empty function, so an agent can tell a near miss from a rewrite.

Given a reference function and a built one that differ only in an immediate
When `rbit score` grades them
Then the function's `distance` is 1 and `max_distance` is 100 per reference instruction

Given a built function that names another register, moves one instruction, or is missing
When `rbit score` grades it
Then each register change adds 5, each moved instruction adds 60, and a missing function's `distance` equals its `max_distance`
