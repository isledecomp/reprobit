# Onboard

An agent handed a bare binary needs a project before any worker can claim a function. `rbit
onboard` turns the binary into one in a single command: it reads the file the way `rbit scan`
does, writes the project the scan drafts, and adds what the platform's splitter and a
decompiler need, so the next step is splitting, then `rbit setup`.

## ONBOARD-1 A Skeleton From a Binary

`rbit onboard <binary> --dir <dir>` copies the binary to `<dir>/reference/`, writes `reprobit.toml` from the scan's draft with that copy as the target's reference, a `.gitignore` that ignores `/.reprobit/`, and `symbol_addrs.txt` with each symbol the file defines whose name is one word, and reports each file it created; it refuses a directory that already holds a `reprobit.toml`.

Given a PS2 ELF `game.elf` defining the function `main` and the data symbol `table`, whose `.comment` names GCC 2.95.2
When `rbit onboard game.elf --dir out` runs
Then `out/reference/game.elf` holds the binary's bytes and `out/reprobit.toml` names the ps2 GCC 2.95.2 compiler and a target whose `reference` is `reference/game.elf` and whose `sha256` is the binary's hash
And `out/symbol_addrs.txt` holds `main = 0x0; // type:func size:0x8`, the format `reference-symbols` reads

Given a directory that already holds a `reprobit.toml`
When `rbit onboard` runs into it
Then it fails and leaves that file unchanged

## ONBOARD-2 A Context File

`rbit onboard` writes `include/ctx.h`, a context in the style of m2ctx for m2c and decomp.me: one C declaration per defined symbol whose name is a C identifier, a prototype-free function declaration for a function and a byte array of its size for data.

Given the PS2 ELF of ONBOARD-1 and a symbol named `operator new` that is no C identifier
When `rbit onboard` runs
Then `include/ctx.h` declares `void main();` and `extern unsigned char table[4];` and nothing for `operator new`

## ONBOARD-3 The Splitter's Config

`rbit onboard` writes the config of the splitter the platform needs: `splat.yaml` for `n64`, `ps1`, `ps2` and `psp`, naming the reference, the platform, `symbol_addrs.txt` and one segment per loaded section, and `config.yml` for a GC or Wii DOL, naming the reference for `dtk`; `splitter` reports which, and a platform with neither gets no config.

Given the PS2 ELF of ONBOARD-1
When `rbit onboard` runs
Then `splitter` is `splat` and `splat.yaml` sets `platform: ps2`, `target_path: reference/game.elf` and `symbol_addrs_path: symbol_addrs.txt`, with a `code` segment at `.text`'s offset

Given a GC DOL
When `rbit onboard` runs
Then `splitter` is `dtk` and `config.yml` sets `object: reference/` and the DOL's name

Given a 32-bit x86 PE
When `rbit onboard` runs
Then it has no `splitter` and writes neither config

## ONBOARD-4 The Split Runs Through the Catalog

With `--split`, `rbit onboard` installs the splitter from the catalog and runs it in the project directory, `splat split splat.yaml` or `dtk dol split config.yml split`, stopped after `--timeout` seconds, 600 by default; it reports `split` with the tool, the arguments, the exit status and `timed_out`, and a split that fails or runs out of time fails the command while the skeleton stays.

Given a catalog whose `splat` records its arguments and exits 0
When `rbit onboard game.elf --dir out --split` runs on the PS2 ELF of ONBOARD-1
Then it succeeds, the tool ran in `out` with `split splat.yaml`, and `split` reports status 0

Given a `splat` that exits 3
When `rbit onboard --split` runs
Then it fails with `split` reporting status 3, and `out/reprobit.toml` exists

Given a `splat` that runs longer than `--timeout 1`
When `rbit onboard --split --timeout 1` runs
Then it fails with `split` reporting `timed_out`
