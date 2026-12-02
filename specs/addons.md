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

## ADDON-4 A Script Lists an Object Only Through a Handle

A script reaches an object only through a handle `rbit` made from bytes it read. A handle lists its symbols and sections (`name`, `address`, `size`, `kind`), a function's bytes as a Lua string, and a function's relocations (`offset`, `target`, `kind`).

Given a handle on an i386 COFF function that calls `_g` and reads `_data`
When a script asks for the function's relocations
Then it gets each one's offset within the function, its target and its kind
And a symbol the object lacks gives `nil` and a reason

## ADDON-5 `rbit.decode` Decodes Every Architecture the Decoder Reads

`rbit.decode(handle_or_isa, bytes)` returns each instruction's `offset`, `bytes`, `text`, opcode key `op` and `registers`, for an object's own architecture or a named one. On 32-bit x86 each instruction also has `mnemonic`, `form`, `regs` (full 32-bit names), `displacement` and `flow`, as `reprobit_check::describe` derives them.

Given a big-endian MIPS function `addiu sp, sp, -8; jr ra; nop`
When a script decodes it
Then it gets three instructions whose text names `addiu` and `jr`, and two equal words share an op key

Given an unknown instruction set name
When a script decodes with it
Then the call fails naming the set

## ADDON-6 No Path or `io` Reaches a File

The global `rbit` holds only `decode` and `rewrite`, and neither takes a path; a script that passes one is refused.

Given a script that tries `io.open`, `require`, and a path in place of a handle
When it runs
Then each fails and no file is read

## ADDON-7 `rbit.rewrite` Applies a Rewrite Only When the Checker Accepts It

`rbit.rewrite(handle, args)` runs the rewrite `args` through `reprobit_check::rewrite` on a copy of the handle's bytes. It returns a new handle when the checker accepts, or `nil` and the checker's reason when it refuses. It never writes a file and never changes the handle it was given.

Given two independent moves in a function
When a script reorders them
Then it gets a new handle with the moves swapped, and the old handle is unchanged

Given a move and an add that reads its result
When a script reorders them
Then it gets `nil` and a reason
