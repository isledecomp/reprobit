# Add-ons

An add-on is a Lua script `rbit` runs in a sandbox, as Blender runs Python add-ons: Rust
decodes, rebuilds and certifies, and the script proposes. See [docs/addons.md](../docs/addons.md).

## ADDON-1 An Add-on Is a Pinned Lua Catalog Tool

A catalog tool of `kind = "addon"` names its script with `entry = "init.lua"` and pins its download by SHA-256, and `rbit` runs that script on Lua 5.4, or on Luau in a build with the `luau` feature.

Given the built-in catalog
When each tool of `kind = "addon"` is read
Then its `entry` is `init.lua` and each of its fetches carries a `sha256`

Given a script that defines a function `propose` returning `{ { "schedule" } }`
When the host loads it and calls `propose`
Then the call returns that table as JSON

## ADDON-2 The Sandbox Has No Way Out

A script sees no `io`, `os`, `debug`, `package` or `require`, no `load`, `loadfile` or `dofile`, and no `string.dump`, so it can neither touch files nor run bytecode.

Given a script that reads each of those globals
When it runs
Then each is `nil`

Given a precompiled chunk
When the host is asked to load it
Then the load fails as an error and runs nothing

## ADDON-3 Each Call Stops on Its Limits With a Typed Stop

Each call runs under an instruction budget, a memory limit and a timeout, each raisable by a lead; a call that reaches one ends with the stop `budget`, `memory` or `timeout` rather than a script error.

Given a script that loops forever and a budget of 10,000 instructions
When it is called
Then the call stops with `budget`
And with the budget raised past the timeout of 50 ms, it stops with `timeout`

Given a script that builds a 64 MiB string under a 4 MiB memory limit
When it is called
Then the call stops with `memory`

Given a script that calls `error("no")`
When it is called
Then the call fails with the script's message, not a stop
