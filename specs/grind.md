# Grind

`rbit grind` searches compiler states, such as declaration-only preludes and register renames,
until one function's bytes match the same function in a reference object.

## GRIND-1 The Step's Reference Object Is the Default

With no `--reference-object`, grind compares against the `reference-object` the step names, so a project set up for `rbit score` needs no path repeated.

Given a compile step that names `reference-object = "reference/main.obj"`
When `rbit grind --step <step> --symbol <function>` runs without `--reference-object`
Then it searches against `reference/main.obj` and finds the same match as with the flag

Given a compile step that names no `reference-object`
When `rbit grind` runs without `--reference-object`
Then it exits 2 with a `usage` error that names the step
