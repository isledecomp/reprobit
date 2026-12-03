# Kernel Gaps From AoZ

The gaps an AoZ (PS2, mwccps2 C++) project hit in `rbit`, as aoz-37 reported them from
sessions edc09bb4 (2026-12-02) and 9eed4f78 (2026-12-03). Each item quotes a session and was
not re-tested on HEAD; `[R]` marks one seen in more than one session. Where a requirement
already covers an item, it is named: re-test the item on HEAD before working on it or ruling
it out.

The goal these feed: `rbit` is a kernel for decompilation and recompilation. The engine holds
compiler-neutral primitives and hook points; Lua and Luau add-ons, pinned catalog tools like
Blender extensions, hold compiler and platform knowledge; templates start a project for one
platform and compiler. No compiler or platform knowledge goes into core.

## Engine

| # | Gap | Covered by |
| --- | --- | --- |
| 1 | `[R]` No step timeout and no check that the Docker child is gone: three `rbit -q build` "hung for 22 min at ~95% CPU each"; a scratch compile hung over 8 minutes | BUILD-1, BUILD-2, BUILD-8, BUILD-10 |
| 2 | `[R]` No build lock: two `rbit build` runs in one project race on the build stage, as AoZ's live server's build and a full build did | BUILD-3 |
| 3 | The step cache key leaves out `[paths]`: probes got "1 from cache" after `[paths]` changed | BUILD-4 |
| 4 | `[R]` No read-only progress view: `rbit live` is unrecognized, so AoZ's `tools/live.py` runs its own ninja, which races the main build | SCORE-13, SCORE-14 |
| 5 | A `[[step]]` naming a second compiler from `toolchain.tools` "ran natively and failed with exit 126" (per step; the per-source `// COMPILER:` item is separate) | BUILD-7 |
| 6 | `rbit tool run <compiler>` refuses ("runs in a container; call it from a project step"), so AoZ builds a throwaway project per compile, about 5.6 s each | none |
| 7 | Steps have no cwd option, so relative paths in `args` fail with "Path not found" | BUILD-5 |
| 8 | `rbit locate` on the SDK archives: "38 members linked, 688 functions found, 160 ambiguous"; AoZ's `sdkmatch.py` finds 94 members; cause not known | LOCATE-1 to LOCATE-10 |
| 9 | Triage distance often disagrees with AoZ's fncmp word counts; triage should rank by the measure the verdict uses | TRIAGE-1 |
| 10 | In mwccps2 a source file's byte size changes earlier functions' code (at 225,242 bytes two functions shift 4 words; from 225,276 both match), so each edit needs a whole-file rescore, perhaps in `submit`; cause inferred | WORK-9 |
| 11 | Users tried `rbit compilers` (unrecognized); `rbit tool list` exists, so finding a compiler is a discoverability gap | TOOLS-15, TOOLS-16 |

Primitives the earlier AoZ list adds: a toolchain and flags per step; compiling a source as if
it sat at a given tree path; scratch builds kept apart from the header scan; ELF relocation
addend comparison, possibly in `reprobit-check`.

Hook points for add-ons: verdict, source metadata, symbol-map import, and scorer.

## Add-ons

| # | Gap |
| --- | --- |
| 12 | m2c: find or bundle m2c with MIPS and mwcc C++ support, so no repo points a draft script at another checkout's `tools/ext/m2c` (AoZ: `tools/draft.py`) |
| 13 | mwcc: a deterministic search over source spellings and declaration orders, seeded with tricks that won before |
| 14 | mwccps2: set `MWCIncludes` in the container environment; every compile prints "Environment variable 'MWCIncludes' not found", which AoZ works around in `tools/rbitproj.py:58-59` |

Also `mwccps2`, `mips-elf-verdict`, and splat-style symbol-map readers, shared as add-ons.

## Templates

| # | Gap |
| --- | --- |
| 15 | A worker-brief template: coordinators repeat about 15 lines in every brief, and each worker reads 31 rules files |

Also templates for PS2 mwccps2 C++ and PS2 ProDG ee-gcc, possibly as catalog `kind = "template"`.

## Additions From the AoZ Review

aoz-37 added these after reviewing the list on 2026-12-03.

| # | Gap |
| --- | --- |
| 16 | `mwccps2` add-on: read a source's `// COMPILER:` and `// FLAGS:` lines through the source-metadata hook (AoZ `tools/srcmeta.py`), cover mwccps2's path-length codegen effect, and check the linker-script bits (AoZ `tools/fncmp.py:208-215`) |
| 17 | `mips-elf-verdict` add-on: check relocation addends and file-local data (AoZ `fncmp.py:47-62`, `141-165`) |
| 18 | The scorer hook steers `permute`, `grind` and `flags`; today `rbit permute` takes no outside score, so AoZ's `permute.py:202-209` parses fncmp's output with a regex |
| 19 | `build.ninja`: AoZ's `configure.py:33-104` writes `rule rbit` by hand; either `rbit` writes `build.ninja`, or the docs say why each repo writes its own |
| 20 | Every AoZ tool that wraps `rbit` or repeats its work has an `rbit` equivalent or a decision: fncmp, rbitproj, configure, srcmeta, permute, link, live, draft, claimed (vs `claim`), regress (vs `score --regressions`), check (vs `verify`), sdkmatch, sdklink and tumap (vs `locate`), disasm and objdis (vs `objdiff`) |
| 21 | A template mechanism: catalog `kind = "template"` and `rbit onboard --template <id>`, so anyone can publish a template; the PS2 mwccps2 C++ and ProDG ee-gcc templates prove it, and hook add-ons publish through the catalog the same way |
| 22 | OpenGodHand (SN ProDG ee-gcc 2.95.3 through its own `tools/eecc.py`, `tools/configure.py:185`) is the reference for the ee-gcc template, and an onboarding test if it fits |
