# Errors

A failed command reaches an agent as JSON from `rbit --json` or as an MCP error. The agent
decides from the error whether to wait and retry or to change its input, so the error says
which, in the same shape on both paths.

## ERROR-1 A Typed Failure

A failed command's JSON error carries `error`, its message; `kind`, one of `io`, `network`, `usage` and `failed`; and `retryable`, true only where the same call can succeed later unchanged.

Given a project directory
When `rbit --json score` names an object that does not exist
Then it exits 2 with `kind` `io`, `retryable` false, and an `error` that names the object

Given an MCP server
When an agent calls `score` with an object that does not exist
Then the reply is an error whose text parses to the same `kind` and `retryable`

## ERROR-2 An Unreachable Host

A download that cannot reach its host fails with `kind` `network` and `retryable` true, and gives up on a host that does not answer instead of waiting without end.

Given a catalog whose compiler downloads from a port nothing listens on
When `rbit --json tool install` installs it
Then it exits 2 with `kind` `network` and `retryable` true

## ERROR-3 A Command Line That Does Not Parse

With `--json`, a command line that names an unknown command or flag prints the typed JSON error with `kind` `usage`, as a failed command does.

Given any directory
When `rbit --json` runs with an unknown command, or a known command with an unknown flag
Then it exits 2 and stdout holds `kind` `usage`, `retryable` false, and an `error` that names the rejected word

Given any directory
When `rbit --json --help` runs
Then it prints the help and exits 0

## ERROR-4 A Verify With Nothing To Compare

`verify` is the only command that certifies a match, so on a project with no `[[target]]` it fails as a `usage` error that says what to add, and `status` names that fix as the next step instead of `rbit verify`.

Given a project whose `reprobit.toml` declares no `[[target]]`
When `rbit --json verify` runs, or an agent calls the `verify` tool
Then it exits 2, or the reply is an `isError` result, with `kind` `usage`, `retryable` false, and an `error` that names `[[target]]`

Given the same project
When `rbit --json status` runs
Then `next` names `[[target]]` and not `rbit verify`
