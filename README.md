# ReproBit

![ReproBit: a dot-matrix R assembled from individual bits](docs/assets/reprobit-mark.svg)

**An umbrella for game decompilation, recompilation, and reconstruction projects: one CLI
that fetches the original compilers and the community's tools, rebuilds a binary byte for
byte, and shows why the result can be trusted.**

`rbit` is built for AI agents first and people second. Every command answers in JSON with
`--json`, names the next step when something is missing, and exits 0, 1 (a negative result,
such as a mismatch), or 2 (an error).

- **One catalog, nothing vendored.** [`catalog/tools.toml`](catalog/tools.toml) names 36
  tools, Flash's ffdec and Ruffle among them, and the 230 compilers decomp.me serves for 17 platforms: PS1, PS2, PSP, N64,
  GameCube and Wii, DS, 3DS, Wii U, GBA, Saturn, Dreamcast, Xbox 360, Switch, Win32, and
  more. Each download is checked against a digest, installed per user, and removable by
  `rbit`; `reprobit.lock` pins what a project used.
  Compilers that are not free to redistribute, such as the original Xbox's XDK, join through
  a team catalog in [`REPROBIT_CATALOGS`](docs/catalog.md#your-own-catalog) and run under
  the same Win32 runners.
- **Any host.** Apple Silicon and Intel macOS, x86-64 Linux, and Windows. Win32 compilers
  run under Wine, wibo, or a Wine container; Linux compilers run natively or in Docker or
  OrbStack; macOS builds run natively where they exist.
- **Honest matches.** A step sees only its declared inputs, never the original binary.
  `rbit verify` rebuilds from scratch and writes a report that names the compiler's content
  digest and every input and output. A project with no `[[target]]` has nothing to compare,
  so `verify` fails with a usage error instead of passing, and `rbit status` asks for a target.
- **Agent surfaces.** [Plugins](docs/agents.md) for Claude Code, Codex, Antigravity, and pi,
  each with the same [skills](plugins/reprobit/skills) and subagents sized to that harness's
  models, and a model-free plugin for any other agent. Agents call the CLI, which costs no
  tool-schema tokens; an MCP server (`rbit mcp`) is an opt-in plugin of its own.
- **Small disks.** Writing commands sweep idle downloads, tools and step cache once a day,
  `rbit space` lists every byte ReproBit holds, and `rbit gc` frees what can be fetched or
  rebuilt, so a project fits a 128 or 256 GB laptop. See [Disk](docs/disk.md).

## Install

```sh
cargo install --locked --git https://github.com/xsyetopz/reprobit-next reprobit
```

Release binaries for each host are attached to version tags. Tools install under
`rbit tool home`: `~/Library/Application Support/ReproBit` on macOS,
`$XDG_DATA_HOME/reprobit` on Linux, `%LOCALAPPDATA%\ReproBit` on Windows, or
`$REPROBIT_HOME`. `rbit tool remove --all` deletes everything there.

In Claude Code, the plugin brings the skills and the subagents; they run `rbit` in the shell:

```sh
claude plugin marketplace add xsyetopz/reprobit-next
claude plugin install reprobit-agents@reprobit
claude plugin install reprobit-mcp@reprobit   # optional: the MCP server, for agents without a shell
```

[Agents](docs/agents.md) covers Codex, Antigravity, pi, and other harnesses.

## Use

```sh
rbit tool list ps2                     # search the catalog (--kind compiler|tool|runtime|sdk|addon)
rbit compilers                         # the same as rbit tool list --kind compiler
rbit tool run objdiff-cli -- --version # install on first use, then run
rbit init --compiler decompme/n64/ido7.1
rbit status                            # what is ready, and the next step
rbit setup                             # install the toolchain, write reprobit.lock
rbit build                             # incremental build
rbit diff                              # where the build differs from the original
rbit verify                            # cold build, byte comparison, trust report
rbit score                             # per-function grades: exact, reloc, different, missing
rbit progress                          # matched/total functions per unit from the last score; builds nothing
rbit score --regressions               # fail only when a function that matched before stopped
rbit objdiff                           # write objdiff.json for objdiff and objdiff-cli report
rbit locate game.elf libsdk.a          # which library functions the binary links, and where
rbit behave                            # recompiled targets: same command, same output?
rbit scan game.exe                     # crypto tables, imports, debug data, source names, strings
rbit repair                            # after an edit, drop preludes no longer needed
rbit import compile_commands.json      # compile steps from CMake, Ninja, Meson, or Bear
rbit space                             # what ReproBit holds on disk, and what gc frees
rbit gc --dry-run                      # list, then drop, downloads, scratch, and idle cache
```

[`examples/grind`](examples/grind) is a complete MSVC 4.2 project that starts one byte
away from its original and shows `rbit grind` finding the compiler state that closes it.

## Documentation

- [Project file](docs/project.md): `reprobit.toml` steps, targets, and preludes.
- [Catalog](docs/catalog.md): tool entries, fetch kinds, and adding your own catalog.
- [Runners](docs/runners.md): how Win32 and Linux compilers run on each host.
- [Add-ons](docs/addons.md): Lua scripts that propose rewrites per compiler, such as `msvc-4x`, and the host that certifies them.
- [Agents](docs/agents.md): the skills, plugins per harness, subagents, and the opt-in MCP server.
- [Disk](docs/disk.md): what `rbit space` reports and what `rbit gc` removes.
- [Research notes](docs/research.md): the projects and tools this builds on.
- [Decisions](docs/decisions.md): packaging and disk choices, with their evidence.

The schemas in [`schemas/`](schemas) describe both documents for editors; `rbit schema`
prints the same JSON Schema.

## License

LGPL-3.0-only. See [NOTICE](NOTICE) for provenance. Compilers and tools keep their own
licenses; ReproBit redistributes none of them.
