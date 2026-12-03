# Notes for ps2-prodg-eegcc

Source: the build of OpenGodHand (`tools/eecc.py`, `docs/decomp.md`). The skeleton keeps the compile flags and the compiler; it leaves out what that project does around the compiler.

- Assembler. For SN packages OpenGodHand's `-c` runs as `-S` followed by SN's `ps2eeas` 1.8.19.316, which ships in the `ee-gcc2.95.2-273a` package, because it keeps a `nop` after `mtc1` as the game does. The skeleton does the same in two steps: `ee-gcc -S` writes `obj/<name>.s`, and `decompme/ps2/ee-gcc2.95.2-273a:ps2eeas -G0` assembles it. On 187 OpenGodHand functions in six units this matched all of them (70 exact, 117 reloc); with the package's own assembler through `-c`, two differed in exactly those `nop`s.
- Short loops and divides. OpenGodHand's `tools/shortloop.py` pads loops under six instructions with `nop`s and its `divnop` tags pad around `div.s`; both run between the compiler and `ps2eeas`. The skeleton leaves them out, and no function of those six units needed either; a unit with such a loop needs the same pass here.
- Object symbol table. The EE assemblers write local symbols after the globals; GNU `objcopy` rewrites the table so every local precedes the globals. Run it on each object before a link or a diff.
- Library units. The compiler here, `ee-gcc2.95.3-136`, is the one OpenGodHand builds its game code with (`DEFAULT` in `tools/eecc.py`). That project's SCE library units (`src/sce`, the ones that save registers with `sd`) name `ee-gcc2.9-991111` or another package per object; give such a unit its own step with that compiler.
- Per-source overrides. OpenGodHand lets a source name another compiler package or flags in a header comment; here, change `compiler` and `args` of the step for that source.
