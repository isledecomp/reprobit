# Tools

A catalog tool is one install under the ReproBit home. A project step, `rbit tool which` and
`rbit tool run` name a command of it, and the same name finds the same file on every host,
because a project file is shared between machines.

## TOOLS-1 A Win32 Command Named Without Its Extension

A command named without `.exe` finds the install's `<name>.exe`, at the root or nested under a directory such as `bin/`, on every host.

Given an install whose only executable is `bin/tool.exe` and whose catalog entry has no `bin` map
When `rbit tool which` names the command `tool`
Then it prints the path of `bin/tool.exe`

## TOOLS-2 Naming the Commands of a Tool Without a `bin` Map

A tool with no `bin` map, run without a command name, fails and names the files in its `bin/` directory.

Given an install whose only executable is `bin/tool.exe` and whose catalog entry has no `bin` map
When `rbit tool which` names no command
Then it exits 2 and the error names `tool.exe`

## TOOLS-3 A Tool That Needs a Runner Runs from the Command Line

`rbit tool run <tool> [args...]` runs a tool that does not run on the host through the runner a project step would use for it (the `runner` of the `reprobit.toml` in the current directory, else `auto`), staged like a step: the tool is the toolchain, the current directory is the working directory, and the files the run writes there are written back to the current directory; a tool that runs on the host runs natively with the real current directory.

Given a tool with `runs = "linux-x86_64"`, `runner = "docker"`, and a file `main.c` in the current directory
When `rbit --json tool run second:cc main.c out.o` runs
Then a container starts with the tool's install mounted as the toolchain
And the container was given `main.c`
And the `out.o` the run wrote is in the current directory

## TOOLS-4 A Staged Run Sees Only the Files It Is Given

A staged `rbit tool run` gives the run only the files and directories its arguments name inside the current directory, plus the project's header files when the current directory holds a `reprobit.toml`; it refuses, before starting anything, an argument that names an existing path outside the current directory (absolute, through `..`, or through a link), an argument that climbs out of it with `..`, or a target's reference binary, and passes any other argument that names no file on unchanged (an output name or a switch).

Given a staged tool, a `sibling.c` next to `main.c` that no argument names, and a file outside the current directory
When `rbit --json tool run second:cc main.c ../outside.c` runs
Then it exits 2 and the error names `../outside.c`
And no container started
When `rbit --json tool run second:cc main.c` runs
Then the container was not given `sibling.c`

## TOOLS-5 A Path Glued to a Flag Is Staged and Checked Like a Bare Path

In a staged `rbit tool run`, an argument made of a flag prefix and a path, `-X<path>` (one letter after a single dash) or `--name=<path>`, is handled like the bare path: the path is staged when it names an existing file or directory below the current directory, and the run is refused, before anything starts, when it is absolute or names an existing path outside the current directory, climbs out of it with `..`, or is a target's reference binary. The argument reaches the program as written. A remainder that is not absolute and names nothing below the current directory, such as the `4,p` of `-O4,p`, makes the argument a plain switch.

Given a staged tool, a directory `include/` holding `types.h`, and a file outside the current directory
When `rbit --json tool run second:cc -Iinclude main.c` runs
Then the container was given `include/types.h` and the program got `-Iinclude`
When `rbit --json tool run second:cc -I<outside dir>`, `--out=../outside.c` or `--ref=reference/app.bin` runs
Then it exits 2 and no container started

## TOOLS-6 A Command Unpacked Without File Modes Runs

On a Unix host, every command a tool's `bin` map names is executable after install, though the archive it came in stores no file modes.

Given a zip archive written with no Unix modes whose `bin/cc` is a shell script, and a catalog entry with `bin = { cc = "bin/cc" }`
When the tool is installed and `rbit tool run <tool>:cc` runs
Then the script runs and exits 0

## TOOLS-7 An `sdk` Entry Installs Library Archives and Reports Their Directories

A catalog entry of kind `sdk` holds a library or SDK archive. `rbit tool install` unpacks it, like any tool, and reports its install root and the absolute `lib` and `include` directories its `lib` and `include` lists name, each relative to the root. An install fails, and leaves nothing behind, when a listed directory is not in the unpacked archive.

Given an `sdk` entry whose zip holds `lib/libc.a` and `include/stdio.h`, with `lib = ["lib"]` and `include = ["include"]`
When `rbit --json tool install <sdk>` runs
Then the output names the install root, a `lib` list holding `<root>/lib` and an `include` list holding `<root>/include`
When the entry lists `include = ["missing"]`
Then the install exits 2 and the error names `missing`
And the tool is not installed

## TOOLS-8 An `sdk` Is Never Run

An `sdk` has no commands. `rbit tool which`, `rbit tool run`, and a project step that names one of its files as a command are refused with an error that names the tool as an `sdk`, and an `sdk` entry with a `bin` map fails to install.

Given an installed `sdk` that holds the file `bin/tool`
When `rbit --json tool which <sdk> tool` and `rbit --json tool run <sdk>:tool` run
Then each exits 2 and the error contains `sdk`
When an `sdk` entry has `bin = { tool = "bin/tool" }` and `rbit tool install` runs
Then it exits 2 and the error contains `sdk`

## TOOLS-9 A RAR or 7z Archive Unpacks

A `url` fetch unpacks a RAR (version 4 or 5) or a 7z archive by content, with the same `strip` and path rules as a zip: an entry that climbs out of the install with `..` or starts at a root is unpacked inside the install and never outside it.

Given a 7z archive and a RAR archive that each hold `lib/a.lib` and `include/a.h`
When each is installed as a tool
Then the install holds `lib/a.lib` and `include/a.h` with the archive's bytes
Given a 7z archive with an entry named `../escape.txt`
When it is installed
Then `escape.txt` is in the install and no `escape.txt` exists beside the install directory

## TOOLS-11 A Tar Hard Link Names a File in the Install

A tar entry that hard-links to another entry is unpacked as a second name for that entry's file inside the install, wherever `rbit` runs from; a hard link to a file the install does not hold fails the install and names the link.

Given a tar archive holding `bin/flex++` and a hard link `bin/flex` to it
When it is installed as a tool
Then the install holds `bin/flex` and `bin/flex++`, both with the file's bytes
Given a tar archive whose hard link `bin/bad` names `missing.txt`, which the archive does not hold
When it is installed
Then the install fails, naming `bin/bad`

## TOOLS-10 The Built-in `sdk` Entries Are Pinned

Every built-in `sdk` entry has `license = "proprietary"`, a `homepage`, a `version`, a `summary`, and one or more fetches, each with an `https` `url` and a 64-digit `sha256`, and none has a `bin` map. The catalog holds the 41 PS2 SDK archives of the archive.org item `ps2_sdks` under the ids `ps2-sdk/<name>`.

Given the built-in catalog
When its entries of kind `sdk` are listed
Then there are at least 41, each with the fields above
And each id starts with `ps2-sdk/` and each `url` starts with `https://archive.org/download/ps2_sdks/`

## TOOLS-12 A Debian Package Unpacks Its Data

A `url` fetch whose download is a Debian `.deb` unpacks the `data.tar` it holds, compressed with gzip, xz or zstd or stored, with the same `strip` and path rules as a tar, and keeps its symlinks as links; a `.deb` without a `data.tar` fails the install and says so.

Given a `.deb` whose `data.tar.xz` holds `usr/bin/tool` and a symlink `usr/bin/t` to `tool`
When it is installed as a tool with `strip = "usr"`
Then the install holds `bin/tool` with its bytes, and `bin/t` is a link to `tool`
Given a `.deb` that holds only `debian-binary` and `control.tar.gz`
When it is installed
Then the install fails, naming `data.tar`

## TOOLS-13 A Mac Installer Package Unpacks Its Payloads

A `url` fetch whose download is a macOS flat package (`.pkg`, a xar archive) unpacks the cpio archive in each `Payload` it holds, the component packages of a product archive included, whether the payload is gzip or pbzx compressed, with the same `strip` and path rules as a tar; files keep their execute bit, symlinks stay links, and a symlink that points outside the install fails the install and names the link.

Given a product `.pkg` whose component `tool.pkg/Payload` is a gzip cpio holding `./usr/local/bin/tool` with mode 0755, `./usr/local/lib/libt.dylib`, and a symlink `./usr/local/lib/libt.1.dylib` to `libt.dylib`
When it is installed as a tool with `strip = "usr/local"`
Then the install holds `bin/tool` with its bytes and its execute bit, `lib/libt.dylib`, and `lib/libt.1.dylib` as a link to `libt.dylib`
Given a `.pkg` whose `Payload` is pbzx compressed and holds `./bin/tool` and `../escape.txt`
When it is installed
Then the install holds `bin/tool` and `escape.txt`, and no `escape.txt` exists beside the install directory
Given a `.pkg` whose `Payload` holds a symlink `lib/evil` to `../../outside`
When it is installed
Then the install fails, naming `lib/evil`

## TOOLS-14 A Host Tool Run Gets Its Catalog Environment

`rbit tool run` of a tool that runs on the host sets the `env` its catalog entry names, with `${TOOLCHAIN}` and `${TOOLCHAIN_ROOTED}` spelling the tool's install directory and `${TEMP}` the system temporary directory, so a tool whose libraries sit beside it, such as radare2's, finds them.

Given a host tool whose `bin/cc` exits 0 only when `$LIBDIR/marker` exists, whose install holds `lib/marker`, and whose entry sets `env = { LIBDIR = "${TOOLCHAIN}/lib" }`
When `rbit tool run <tool>:cc` runs
Then it exits 0

## TOOLS-15 Listing Catalog Tools by Kind

`rbit tool list --kind <kind>` lists only the catalog entries of that `kind` (`compiler`, `tool`, `runtime`, `sdk` or `addon`), together with the text filter and `--installed`; an unknown kind fails with exit 2 and names the known kinds. The MCP `tool_list` tool takes the same `kind`.

Given a catalog holding the compiler `fake-cc` and the add-on `fake-addon`
When `rbit tool list --kind addon` runs
Then every row has `kind` `addon` and the rows include `fake-addon` and not `fake-cc`
Given the same catalog
When `rbit tool list --kind nonsense` runs
Then it exits 2 and the error names `nonsense`, `compiler` and `addon`
Given the same catalog
When the MCP `tool_list` tool is called with `kind` `addon`
Then every row has `kind` `addon`

## TOOLS-16 `rbit compilers` Lists the Compilers

`rbit compilers [FILTER]` is `rbit tool list --kind compiler [FILTER]`, with `--installed` and `--json` too.

Given a catalog holding the compiler `fake-cc` and the add-on `fake-addon`, with `fake-cc` installed
When `rbit compilers --installed` runs
Then the rows are exactly those of `rbit tool list --kind compiler --installed`, and they include `fake-cc` and not `fake-addon`

## TOOLS-17 An Install Whose Pinned Files Changed Is Replaced

An install's receipt records the `verify` pins of the catalog entry it was made from, and `rbit` reuses the install only while the entry still pins the same files and digests. When the catalog re-pins a file and keeps the version, as an edited add-on script or template does, the next use installs the tool again from its `get` downloads instead of running the old copy. A file edited on disk under unchanged pins is not reinstalled, so verification still refuses it (EVIDENCE-3).

Given the add-on `fake-addon` installed from a script `A`
When the catalog pins a script `B` in its place, with the same version, and `rbit tool install fake-addon` runs
Then the installed `init.lua` holds `B`

Given the same install with its `init.lua` edited on disk, and the catalog unchanged
When `rbit tool install fake-addon` runs
Then the edited `init.lua` is kept
