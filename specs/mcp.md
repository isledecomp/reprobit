# MCP

`rbit mcp` serves the commands to agents. Every reply enters an agent's context, and
harnesses persist or cut off large tool results, so a reply stays inside a fixed budget and
says what it changes.

## MCP-1 One Copy of the Result

A tool reply carries its JSON result once, as compact text, with no `structuredContent` copy.

Given a set-up project
When an agent calls the `verify` tool
Then the reply's one text item parses to the result, with `identical` true, and the reply has no `structuredContent`

## MCP-2 The Reply Budget

A result over 22,000 characters, about 10,000 tokens of dense JSON, is replaced by an error that names its size, the tool's optional arguments, and the `rbit --json` command to run instead.

Given a library with 400 members that `locate --all` lists one by one
When an agent calls `locate` with `all` true
Then the reply is an error of at most 22,000 characters that names `rbit --json locate` and the `all` argument

## MCP-3 What a Tool Changes

Each tool declares `readOnlyHint`, and a tool that deletes what it cannot rebuild also declares `destructiveHint`, so a harness can approve read-only tools alone.

Given the tool list
When an agent reads its annotations
Then `status`, `progress`, `diff`, `locate` and `space` are read-only, `score` and `setup` are not, and `gc` and `tool_remove` are destructive

## MCP-4 A Chosen Set of Tools

`rbit mcp --tools <names>` lists and serves only the named tools, so an agent loads the schemas it uses, and an unknown name stops the server before it serves.

Given `rbit mcp --tools status,verify`
When an agent lists the tools and then calls `gc`
Then the list holds only `status` and `verify`, and the `gc` call is an error naming the served tools

Given `rbit mcp --tools status,nonsense`
When the server starts
Then it exits 2 with an error that names `nonsense` and the known tools

## MCP-5 The Server Is Opt-In

The skills plugins register no MCP server, because a CLI call costs an agent no schema tokens; only the `reprobit-mcp` plugin registers `rbit mcp`.

Given every plugin under `plugins/`
When their manifests and `mcp_config.json` files are read
Then only the `reprobit-mcp` plugin names an MCP server

## MCP-6 A Bad Request Does Not End the Session

A line that is not JSON gets a JSON-RPC parse error, and a call that fails gets `isError` with the failure's JSON, so one bad request never stops the server from answering the next.

Given a session that sends a line that is not JSON and then a `verify` call on a directory with no `reprobit.toml`
When the server answers
Then the first reply is error `-32700` with a null id, and the second is an `isError` result whose text has `kind` `io` and `retryable` false
