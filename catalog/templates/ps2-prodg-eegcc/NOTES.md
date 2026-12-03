# Notes for ps2-prodg-eegcc

Source: the build of OpenGodHand (`tools/eecc.py`, `docs/decomp.md`). The skeleton keeps the compile flags and the compiler; it leaves out three things that project does around the compiler.

- Assembler. For SN packages `-c` there runs as `-S` followed by SN's `ps2eeas` 1.8.19.316, which ships in the `ee-gcc2.95.2-273a` package, because it keeps a `nop` after `mtc1` as the game does. This template compiles with `-c`, which uses the package's own assembler, so an object may differ from the game's in those `nop`s.
- Object symbol table. The EE assemblers write local symbols after the globals; GNU `objcopy` rewrites the table so every local precedes the globals. Run it on each object before a link or a diff.
- Per-source overrides. OpenGodHand lets a source name another compiler package or flags in a header comment; here, change `compiler` and `args` of the step for that source.
