# Scan

An agent reading an unfamiliar binary first wants its landmarks: which algorithms it carries,
what it asks the system for, and what text it holds. `rbit scan` finds all three from the file's
bytes alone, with no disassembler, so it runs on any binary, a raw ROM included. It reimplements
the idea of three byte-only passes in replica (GPL-3.0) and shares none of its code.

## SCAN-1 Crypto Constants

Each known crypto or checksum table or initial value found in the file is reported with its name, file offset and byte order.

Given a file holding the AES S-box at offset 7, the CRC-32 table as little-endian words at offset 100, and the SHA-256 initial values as big-endian words at offset 200
When `rbit scan` runs on it
Then `crypto` lists `aes-sbox` at 7, `crc32-table` at 100 little-endian, and `sha256-init` at 200 big-endian

Given a file holding none of them
When `rbit scan` runs on it
Then `crypto` is empty

## SCAN-2 Tagged Imports

Each imported function of an executable is listed with its library and the purposes its name shows, such as `file` or `registry`, and an import whose name shows none has no tags.

Given a PE importing `CreateFileA`, `RegOpenKeyExA`, `VirtualAlloc` and `Frobnicate` from `KERNEL32.dll`
When `rbit scan` runs on it
Then `CreateFileA` is tagged `file`, `RegOpenKeyExA` `registry`, `VirtualAlloc` `memory`, and `Frobnicate` has no tags
And each lists `KERNEL32.dll` as its library

Given a file that is no executable format
When `rbit scan` runs on it
Then it succeeds and `imports` is empty

## SCAN-3 Strings

Each run of at least `--min` printable characters, 4 by default, is reported with its file offset and encoding, `ascii` or `utf-16le`.

Given a file holding `hello` at offset 1, `abc` after it, and `World` in UTF-16LE
When `rbit scan` runs on it
Then `strings` holds `hello` at 1 as `ascii` and `World` as `utf-16le`, and not `abc`
And with `--min 3` it also holds `abc`

## SCAN-4 The Strings Limit

At most `--limit` strings are listed, the first ones by offset, and `strings_total` counts all of them.

Given a file holding three strings
When `rbit scan --limit 2` runs on it
Then `strings` holds the first two and `strings_total` is 3

## SCAN-5 Debug Data

Each debug record an ELF or PE file carries is listed under `debug` by kind: `dwarf` with its `version`, `dwarf1`, `mdebug` or `stabs` with its section, each distinct `.comment` line as `comment` with its `text`, and the CodeView record as `pdb` with the path the linker wrote as its `text`.

Given an ELF with a version 2 `.debug_info`, an `.mdebug`, and a `.comment` holding `GCC: (GNU) 2.95.2` twice
When `rbit scan` runs on it
Then `debug` lists `dwarf` version 2, `mdebug`, and one `comment` with text `GCC: (GNU) 2.95.2`

Given a PE whose CodeView record names `C:\game\Release\game.pdb`
When `rbit scan` runs on it
Then `debug` lists `pdb` with that path as its text

## SCAN-6 Source File Names

Each distinct source file name in the file's strings, such as the `__FILE__` of an assertion, is listed under `sources` by first offset, however low `--limit` is.

Given a file holding `Assertion failed: p, file src\player.c, line 9`, `game/world.cpp` twice, and `readme.txt`
When `rbit scan --limit 0` runs on it
Then `sources` is `src\player.c` then `game/world.cpp`

## SCAN-7 Container Format

`format` names the file's container, `elf`, `irx`, `pe`, `coff`, `macho`, `dol`, `rel`, `n64` or `nds`, with its architecture, byte order, entry point, the catalog platform it implies where the bytes show one, and its loadable pieces under `segments` by name, file offset, load address and size. A file in none of them has no `format`, and the scan still succeeds.

Given a little-endian MIPS ELF whose flags name the R5900
When `rbit scan` runs on it
Then `format` is `elf` for `mips`, little-endian, with platform `ps2`

Given that ELF with its type set to `0xff80`
When `rbit scan` runs on it
Then `format` is `irx` with platform `ps2`

Given a GameCube DOL with one text section at offset `0x100` loaded at `0x80003100`, and entry `0x80003100`
When `rbit scan` runs on it
Then `format` is `dol` for `powerpc`, big-endian, with platform `gc_wii`, that entry, and a `text0` segment at offset `0x100`, address `0x80003100`

Given a REL module with id 7 and two sections, one of them empty
When `rbit scan` runs on it
Then `format` is `rel` with platform `gc_wii` and a segment for the section that has bytes

Given an N64 ROM in `z64` order and the same ROM byte-swapped to `v64`
When `rbit scan` runs on each
Then both give `format` `n64` for `mips`, platform `n64`, the header's entry point and title, and name their byte order

Given a DS ROM whose header holds a valid CRC, an ARM9 binary, an ARM7 binary and one ARM9 overlay
When `rbit scan` runs on it
Then `format` is `nds` with platform `nds_arm9`, the ARM9 entry, and segments `arm9`, `arm7` and `overlay0` at the offsets and load addresses the header, the overlay table and the FAT give

Given a 32-bit x86 PE, an x86 COFF object, and an x86-64 Mach-O
When `rbit scan` runs on each
Then `format` is `pe` with platform `win32`, `coff` with no platform, and `macho` with platform `macosx`

Given a file of zeros
When `rbit scan` runs on it
Then it succeeds without `format`

## SCAN-8 Symbols

Each function or data symbol the file defines in its symbol table is listed under `symbols` with its name, address, size and kind, `function` or `data`, by address. At most `--limit` are listed, and `symbols_total` counts all of them.

Given an ELF defining the functions `main` at 0 and `helper` at 8 and the data symbol `table`
When `rbit scan` runs on it
Then `symbols` holds `main` then `helper` as `function` and `table` as `data`, each with its size
And with `--limit 1` it holds one symbol and `symbols_total` is 3

## SCAN-9 Compiler IDs

Each compiler the file names is listed under `compilers` with its catalog family as `name`, such as `gcc`, `mwcc` or `msvc`, the `version` its text gives, the `source` it came from, and that text. The sources are `.comment` lines, each DWARF unit's producer, each entry of a PE's Rich header, and strings that name a compiler, such as a Metrowerks copyright; each text is listed once.

Given an ELF whose `.comment` holds `GCC: (GNU) 2.95.2` and whose DWARF unit's producer is `GNU C 3.2 -O2`
When `rbit scan` runs on it
Then `compilers` holds `gcc` version `2.95.2` from `comment` and `gcc` version `3.2` from `dwarf`

Given an MZ file whose Rich header lists product 93 at build 8168 three times
When `rbit scan` runs on it
Then `compilers` holds `msvc` version `8168` from `rich`

Given a file holding the string `Metrowerks CodeWarrior C/C++ x86 V2.4`
When `rbit scan` runs on it
Then `compilers` holds `mwcc` from `string` with that text

Given a file that names no compiler
When `rbit scan` runs on it
Then `compilers` is empty

## SCAN-10 A Drafted Project

With `--draft`, `rbit scan` adds `draft`: a project `name` from the file's stem, the `platform` from `format`, as `candidates` the catalog compilers for that platform whose family and version match a compiler the file names, the first of them as `compiler`, and `toml`, the text of a `reprobit.toml` with that compiler and one `[[target]]` whose `reference` is the binary and whose `sha256` is the binary's hash. With no candidate, `toml` leaves `compiler` commented out for the agent to choose.

Given a PS2 ELF named `game.elf` whose `.comment` holds `GCC: (GNU) 2.95.2`
When `rbit scan --draft` runs on it
Then `draft` names `game` on platform `ps2` with the catalog's ps2 `gcc2.95.2` compilers as `candidates` and the first as `compiler`
And its `toml` parses as a project with that compiler and a target whose `reference` is `game.elf` and whose `sha256` is the file's hash

Given a 32-bit x86 PE that names no compiler
When `rbit scan --draft` runs on it
Then `draft` has platform `win32`, no `compiler`, no `candidates`, and a `toml` with no `compiler` key

Given any file
When `rbit scan` runs on it without `--draft`
Then it has no `draft`

## SCAN-11 Compiler Name Stems Come From the Catalog

A catalog compiler's name may spell its family another way, such as `mwcps2` for `mwcc`. The catalog's `[compiler-stems]` table maps a family `rbit scan` names to the other stems a compiler name may hold, and a later catalog's list for a family replaces the earlier one. `rbit` holds no stem of its own.

Given a catalog compiler `xcc2.95.2` tagged `ps2`, and a PS2 ELF whose `.comment` holds `GCC: (GNU) 2.95.2`
When `rbit scan --draft` runs with a catalog whose `[compiler-stems]` maps `gcc` to `["xcc"]`
Then `draft.candidates` holds `xcc2.95.2`, and without that entry it does not
