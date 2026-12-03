# Runners

A compiler's catalog entry says where its executables run (`runs`), and the project's
`[toolchain] runner` says how. `auto`, the default, picks the first that works on this host:

| Compiler runs on | Windows | macOS | Linux x86-64 |
| --- | --- | --- | --- |
| `host` | native | native | native |
| `windows` (Win32) | native, `subst` drive | Wine, then wibo, then Docker | Wine, then wibo, then Docker |
| `linux-x86_64`, `linux-i386` | Docker | Docker | native |

`rbit status` names the runner it chose; `runner = "native"`, `"wine"`, `"wibo"`, or
`"docker"` forces one. `[toolchain] runs` overrides the catalog for one project.

A step that names another tool, `tool-id:command`, picks its runner from that tool's `runs` in
the same way, so one project can build with a Win32 compiler under Docker and a host
compiler natively. Only tools that `runs` on the `host` skip the runner.

## `rbit tool run`

`rbit tool run <tool> [args...]` uses the runner a step of that tool would use: the `runner` of
the `reprobit.toml` in the current directory, else `auto`. A tool that runs on the host runs
natively in the real current directory. Any other tool (Wine, wibo, Docker, `subst`) is staged
like a step, with the tool as the toolchain and the current directory as the build directory:

- The run is given the files and directories that arguments name inside the current
  directory (a whole argument, or a path glued to a flag: `-Iinclude`, `-I./inc` and
  `--out=x` count like `include`; a remainder naming nothing, such as `4,p` of `-O4,p`, is a
  plain switch), and the project's header files when the
  directory holds a `reprobit.toml`. Nothing else is staged, so it cannot read a reference.
- An argument that names an existing path outside the current directory (absolute, through
  `..`, or through a link), or a target's reference, is refused (also when glued to a flag) before anything starts. An
  argument naming nothing, such as an output name or a `/Fo` switch, is passed through, but
  an output path that climbs out of the directory with `..` is refused.
- Files the run creates or changes are written back to the current directory; `--json` lists
  them as `written`. Output of the run is returned as `log` and printed; `status` is its exit
  code.

## Paths the Compiler Sees

Each runner shows the compiler the same stage: the declared sources, the build directory,
the toolchain, and a temporary directory.

- **Wine and Windows** see a private drive: `R:\source`, `R:\build`, `R:\toolchain`, and
  `R:\Users\reprobit\AppData\Local\Temp` unless `[paths]` says otherwise. Wine runs in a
  private prefix under `.reprobit/wine` whose only drives are `c:` and the stage, so the
  host filesystem is out of reach. On Windows, `subst` maps the stage to the drive.
- **Pinning the spellings.** Some compilers (mwccps2 is one) emit code that depends on the
  path strings they are given: the source, `-I`, and `-o` paths and the working directory.
  `[paths]` sets all four roots to any strings, of any length, and `cwd` plus `args` set the
  rest. For a Win32 compiler the roots are either all DOS paths, each with its own drive
  letter if you like (`S:\src`, `B:\out`; every letter used is mapped to the stage), or, under
  `runner = "docker"` only, all POSIX paths (`/Users/me/game`). Wine resolves a POSIX path
  through its `z:` drive, so the container extracts the stage at those literal paths from `/`,
  mounts the toolchain at its root, and links `z:` to `/`. That is the spelling a compiler gets
  when it is run straight from a host checkout under Wine. A root may not start in a directory
  the container keeps (`bin`, `etc`, `usr`, `wine`, `r`, and similar), and `build` may lie
  inside `source`, so a step with `cwd = "source"` can pass `-o build/x.o`. Mixing DOS and
  POSIX roots is an error, as are POSIX roots under host Wine, which has no `z:` to spare.
- **Docker** receives the stage at `/r` as a tar on stdin and returns the build directory
  as a tar on stdout; only the toolchain is mounted, read-only below `/r`. VM file sharing,
  OrbStack's included, can show a new container a stale copy of a host directory that an
  earlier run deleted or changed, so the writable stage never crosses a bind mount.
- **Native and wibo** pass paths relative to the build directory, such as
  `../source/main.c`, which are the same on every machine and never look like a `/x` switch
  to a DOS-style command line.

## Docker and OrbStack

Docker Desktop, OrbStack, Colima, and Podman all work; `rbit` calls `docker`, or `podman`
when there is no `docker`. Linux compilers run in `debian:bookworm-slim`, pinned by digest,
on `linux/amd64` or `linux/386`. Win32 compilers run in a local `reprobit-wine:2` i386 image
that `rbit` builds once from a Dockerfile it carries. On Apple Silicon both run under
emulation: OrbStack and Docker Desktop provide it, and the first build pulls or builds the
image. Building the Wine image may take `[toolchain] image-timeout` seconds, else
`REPROBIT_IMAGE_TIMEOUT` seconds, else 600; past that it is stopped and the build fails.

Each contained step runs in a container named `reprobit-<pid>-<n>`, which `rbit` removes when
the step ends. A `rbit` killed mid-step cannot, so before a build's first contained step the
next one lists the `reprobit-` containers and removes (`rm -f`) those whose pid is no longer a
live process on this host. A container of a running `rbit` stays. The listing may take 15
seconds, and a sweep that fails never fails the build.

## Wine and Wibo

- **Wine**: `brew install --cask wine-stable` on macOS, or `apt install wine` on Linux.
- **wibo**: `rbit tool install wibo` installs [wibo](https://github.com/decompals/wibo), a
  small Win32 loader for command-line compilers that runs on Linux and macOS without Wine.
  It runs MSVC 4.2 and the Metrowerks compilers; GUI programs and installers need Wine.

## Host Notes

- **Linux x86-64**: i386 compilers need 32-bit libraries, such as
  `dpkg --add-architecture i386 && apt install libc6:i386`, or `runner = "docker"`.
- **Intel macOS 13 and later** and **Apple Silicon**: macOS builds in the catalog, such as
  decomp.me's IDO and EGCS for N64, run natively; Linux and Win32 compilers need Docker,
  OrbStack, Wine, or wibo.
- **Windows**: Win32 compilers run directly. Linux compilers need Docker Desktop with the
  WSL 2 backend.
