# Templates

A template is a project skeleton for one compiler and platform, shipped in the repository as files and pinned in the catalog the way an add-on is. `rbit onboard --template <id>` starts a project from it, so no compiler or platform fact needs to live in `crates/reprobit/src`. See [docs/decisions.md](../docs/decisions.md), "Compiler and Platform Facts Already in Core".

## TEMPLATE-1 A Template Is a Pinned Catalog Tool

A catalog tool of `kind = "template"` ships its files at `catalog/templates/<id>/`, pins each by SHA-256 in `verify` and in its fetches, and holds a `reprobit.toml` skeleton and a `template.toml`. It has no executable.

Given the built-in catalog
When each tool of `kind = "template"` is read
Then each file under `catalog/templates/<id>/` is pinned in `verify` and in a fetch by its SHA-256, the entry has no `bin`, and `reprobit.toml` and `template.toml` are among its files

## TEMPLATE-2 Onboard Starts a Project From a Template

`rbit onboard <binary> --template <id>` installs the template from the catalog and writes `reprobit.toml` as `name = "<binary stem>"`, then the template's `reprobit.toml`, then the `[[target]]` for the copied binary with its SHA-256 (TEMPLATE-10 says when it is a comment); it copies each other template file except `template.toml` into the project; it reports `template`. The compiler the scan drafted is not used. An id that is not a template fails, and nothing is written.

Given a catalog template whose `reprobit.toml` sets `compiler = "fake-cc"` and a note file `NOTES.md`, and the PS2 ELF `game.elf`
When `rbit onboard game.elf --dir out --template fake-template` runs
Then `out/reprobit.toml` parses with `toolchain.compiler` `fake-cc`, name `game` and a target for `reference/game.elf` with the ELF's SHA-256, `out/NOTES.md` exists, `out/template.toml` does not, and `template` is `fake-template`

Given the catalog tool `fake-cc`, which is a compiler
When `rbit onboard game.elf --dir out --template fake-cc` runs
Then it fails, and `out` holds no `reprobit.toml`

## TEMPLATE-3 A Template Names Its Splitter and Splat Compiler

The `template.toml` of a template may set `splitter` (`splat` or `dtk`) and `splat-compiler`; each replaces what the catalog's `splitters` and `splat-compilers` give for the binary.

Given a template whose `template.toml` sets `splat-compiler = "TPL"` and the PS2 ELF
When `rbit onboard --template` runs
Then `splat.yaml` sets `compiler: TPL` under `options`

Given a template whose `template.toml` sets `splitter = "splat"` and a 32-bit x86 PE, which has no splitter by default
When `rbit onboard --template` runs
Then `splitter` is `splat` and `splat.yaml` exists

## TEMPLATE-4 Onboard's Splitters and Splat Compilers Come From the Catalog

Without a template, `rbit onboard` takes the splitter per platform and splat's `compiler` option per compiler from the catalog's `splitters` and `splat-compilers` tables, so a catalog from `REPROBIT_CATALOGS` changes them without a release; an entry of a later catalog wins.

Given an extra catalog with `[[splat-compilers]]` `matches = "ee-gcc"`, `option = "MINE"` and `[[splitters]]` `tool = "dtk"`, `platforms = ["ps2"]`
When `rbit onboard` runs on the PS2 ELF
Then `splitter` is `dtk`

Given an extra catalog with `[[splat-compilers]]` `matches = "ee-gcc"`, `option = "MINE"`
When `rbit onboard` runs on the PS2 ELF
Then `splat.yaml` sets `compiler: MINE` under `options`

## TEMPLATE-5 The Shipped PS2 Templates

The built-in catalog ships `ps2-mwccps2-cpp` and `ps2-prodg-eegcc`. Each names a compiler the catalog lists, a `[[step]]` pattern that compiles one C++ source to an object, `[paths]`, and `splat-compiler`; `ps2-mwccps2-cpp` gets `MWCIncludes` from the `mwccps2` add-on (TEMPLATE-8), and `ps2-prodg-eegcc` passes `-O2 -G0`.

Given the built-in catalog
When the two templates' `reprobit.toml` are read
Then each parses as a project whose `toolchain.compiler` is a catalog compiler (a `kind = "compiler"` tool or a member of the decomp.me collection), whose first step has `inputs` and `outputs`, and the second has `-O2` and `-G0` in its `args`

## TEMPLATE-6 The `mwccps2` Template Ships a Worker Brief

`ps2-mwccps2-cpp` ships `BRIEF.md`, the conventions and loop a worker follows in a project built from it, and `MWCC-RULES.md`, which maps Metrowerks mwccps2 assembly patterns to the C++ that produces them. Both are pinned in the catalog, and `rbit onboard --template ps2-mwccps2-cpp` writes both into the project. The brief names the source markers `// COMPILER:`, `// FLAGS:`, `// FUNCTION:` and `// DRAFT:` and the scratch directory `src/scratch/`.

Given the files of `catalog/templates/ps2-mwccps2-cpp` as a catalog template and the PS2 ELF `game.elf`
When `rbit onboard game.elf --dir out --template <id>` runs
Then `out/BRIEF.md` and `out/MWCC-RULES.md` exist, `out/BRIEF.md` holds each of the four markers and `src/scratch/`, and `out/MWCC-RULES.md` is not empty

## TEMPLATE-7 The PS2 Templates Give the PS2 Type Sizes

Each shipped PS2 template holds a `[tidy.sizes]` table (TIDY-7) for the PS2 EE ABI: `char` 1, `bool` 1, `short` 2, `int` 4, `long` 4, `float` 4, `double` 8, `long long` 8 and `pointer` 4. The sizes are the ones `rbit tidy` held in core before TIDY-7.

Given the two shipped PS2 templates
When their `reprobit.toml` are read
Then each `[tidy.sizes]` holds exactly those nine keys with those values

## TEMPLATE-8 The `mwccps2` Template Hooks Sources

`ps2-mwccps2-cpp` lists the `mwccps2` add-on (ADDON-21, ADDON-22) in `toolchain.tools` and in `[hooks] source`, so a new project reads each source's `// COMPILER:` and `// FLAGS:` and gets `MWCIncludes` without setup. Its step sets no `MWCIncludes` of its own.

Given the shipped `ps2-mwccps2-cpp` skeleton
When it is read
Then `hooks.source` is `["mwccps2"]`, `toolchain.tools` holds `mwccps2`, the catalog lists `mwccps2` as an add-on, and no step has `env.MWCIncludes`

## TEMPLATE-9 The `ps2-prodg-eegcc` Template Builds Game Code With `ee-gcc` 2.95.3-136

`ps2-prodg-eegcc` names `decompme/ps2/ee-gcc2.95.3-136`, the compiler OpenGodHand builds its game code with (`DEFAULT` in its `tools/eecc.py`); only its SCE library units name `ee-gcc2.9-991111`. The template's `NOTES.md` says so, so a project that holds library units knows to give their steps that compiler.

Given the shipped `ps2-prodg-eegcc` template
When its files are read
Then `toolchain.compiler` is `decompme/ps2/ee-gcc2.95.3-136` and `NOTES.md` names `ee-gcc2.9-991111`

## TEMPLATE-10 A Templated Target Is Live Only When a Step Produces It

`rbit setup` refuses a `[[target]]` whose artifact no step writes. Onboard writes the template's `[[target]]` as is when a `[[step]]` of the skeleton lists the artifact (the binary's file name) in `outputs`; otherwise it writes the same lines commented out under a note that says to uncomment them once a step writes the artifact, so the project is valid until its link step exists.

Given a template whose skeleton has no step that outputs `game.elf`
When `rbit onboard game.elf --dir out --template tpl` runs
Then `out/reprobit.toml` parses with no `target`, and holds the lines `# [[target]]` and `# reference = "reference/game.elf"`

Given a template whose skeleton has a step with `outputs = ["game.elf"]`
When the same command runs
Then `out/reprobit.toml` parses with a target whose artifact is `game.elf`

## TEMPLATE-11 The `mwccps2` Template Names a Compiler `splat` Knows

The `splat-compiler` of `ps2-mwccps2-cpp` is `MWCCPS2`, which splat defines in `src/splat/util/compiler.py` (`MWCCPS2 = Compiler("MWCCPS2", uses_include_asm=False)`, read from splat's main branch), and the `ps2-prodg-eegcc` one is `EEGCC`, defined beside it.

Given the shipped `ps2-mwccps2-cpp` template and the PS2 ELF
When `rbit onboard --template` runs
Then `splat.yaml` sets `compiler: MWCCPS2` under `options`

## TEMPLATE-12 The `ps2-prodg-eegcc` Template Assembles With `ps2eeas`

`ps2-prodg-eegcc` compiles each source to assembly with `-S` and assembles it with SN's `ps2eeas` from `decompme/ps2/ee-gcc2.95.2-273a`, as OpenGodHand's `tools/eecc.py` does for SN packages, because `ps2eeas` keeps a `nop` after `mtc1` as the game does and the compiler package's own assembler does not. The package is listed in `toolchain.tools`, and the assembling step reads the first step's output as a `build/` input and writes the object.

Given the shipped `ps2-prodg-eegcc` template
When its `reprobit.toml` is read
Then `toolchain.tools` lists `decompme/ps2/ee-gcc2.95.2-273a`
And the first `[[step]]` has `-S` and `-O2` in its `args` and no `-c`, and outputs a `.s` file
And a later step has `program = "decompme/ps2/ee-gcc2.95.2-273a:ps2eeas"`, reads that `.s` file as a `build/` input, and outputs an object

## TEMPLATE-13 The `ps2-prodg-eegcc` Template Hooks `mips-elf-verdict`

`ps2-prodg-eegcc` lists the `mips-elf-verdict` add-on in `toolchain.tools` and in `[hooks] verdict`, so a project started from it checks relocation addends (ADDON-18) and, once a step's map lists the targets, call and address targets (ADDON-40, ADDON-42) instead of grading them `reloc` unchecked.

Given the shipped `ps2-prodg-eegcc` template
When its `reprobit.toml` is read
Then `toolchain.tools` and `hooks.verdict` both list `mips-elf-verdict`

## TEMPLATE-14 The `ps2-mwccps2-cpp` Template Hooks `mips-elf-verdict`

`ps2-mwccps2-cpp` lists the `mips-elf-verdict` add-on in `toolchain.tools` and in `[hooks] verdict`, beside the `mwccps2` source hook, so a project started from it checks relocation addends and call and address targets as TEMPLATE-13 does for `ps2-prodg-eegcc`.

Given the shipped `ps2-mwccps2-cpp` template
When its `reprobit.toml` is read
Then `toolchain.tools` and `hooks.verdict` both list `mips-elf-verdict`, and `hooks.source` still lists `mwccps2`
