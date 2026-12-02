# Match

The match skill's scorer, `fnscore.py`, logs each attempt at a function when given
`--source`. Agents skip limits they only read, and per-run match rates fall with each run
(about 12% for runs 1 to 5, then 8%, then 3 to 4% in rac1-decomp's measurements), so the
scorer itself refuses an attempt past the limits the skill states.

## MATCH-1 The Scorer Stops a Function at Its Budget

`fnscore.py --source` prints `STOP` and exits 4 without scoring once the function's log holds `--budget` attempts, 25 by default.

Given a function whose log holds 25 attempts
When `fnscore.py` scores it with `--source`
Then it prints `STOP` and exits 4
And with `--budget 30` it goes on to score, failing with exit 2 on objects that do not exist

## MATCH-2 The Scorer Stops a Stalled Function

`fnscore.py --source` prints `STOP` and exits 4 without scoring once 8 logged attempts in a row failed to lower the best count of differing instructions.

Given a function whose log holds `DIFF 5` and then 8 attempts of `DIFF 5` or more
When `fnscore.py` scores it with `--source`
Then it prints `STOP` and exits 4

Given a function whose log holds `DIFF 5`, then 7 attempts of `DIFF 6`
When `fnscore.py` scores it with `--source`
Then it goes on to score, failing with exit 2 on objects that do not exist

## MATCH-3 The Scorer Stops at Its Timeout

`fnscore.py --source` prints `STOP` and exits 4 once `--timeout` seconds, 3600 by default, have passed since the function's first timed attempt; log rows written before rows carried a time never trigger it.

Given a function whose log holds one attempt timed at 1970-01-01T00:16:40Z
When `fnscore.py` scores it with `--source`
Then it prints `STOP` and exits 4
And with `--timeout 100000000000` it goes on to score, failing with exit 2 on objects that do not exist

## MATCH-4 Each Stop Names Its Reason

The `STOP` line's second word is the typed reason, `budget`, `stall` or `timeout`, and `--stall N` raises the stall limit of 8.

Given a function whose log holds 25 attempts
When `fnscore.py` scores it with `--source`
Then its output starts with `STOP budget`

Given a function whose log holds `DIFF 5` and then 8 attempts of `DIFF 5` or more
When `fnscore.py` scores it with `--source`
Then its output starts with `STOP stall`
And with `--stall 9` it goes on to score, failing with exit 2 on objects that do not exist
