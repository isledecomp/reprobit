---
description: Match one function byte for byte with the reprobit-match skill
argument-hint: "<symbol> <source file>"
---

# Match One Function

Match `$1` in `$2` with the reprobit-match skill. Score with `python3 scripts/fnscore.py <reference.o> <built.o> $1 --source $2` after each `rbit --json -q build`: exit 0 is `MATCH`, exit 1 is `DIFF` (keep going), exit 2 is a wrong path or symbol, exit 3 is `REPEAT` (this exact source was scored; change it first). Change one thing per attempt, keep only edits that lower the count, stop at the skill's budgets, and end with `rbit --json verify`. Edit only `$2`.
