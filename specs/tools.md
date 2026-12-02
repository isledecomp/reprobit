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
