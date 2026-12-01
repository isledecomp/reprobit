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
