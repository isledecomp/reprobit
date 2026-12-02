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
