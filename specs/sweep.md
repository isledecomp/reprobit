# Sweep

ReproBit removes its own leftovers without an `rbit gc`. A command that writes, such as
`rbit setup`, `rbit build`, `rbit verify`, `rbit grind` or `rbit tool install`, ends with a
sweep. The sweep removes downloaded archives, tool installs and step-cache entries that nothing
needs and nothing used recently, because `rbit setup` or the next build fetches or rebuilds
them. It keeps what is reusable and needed: a tool the project names, anything used within the
last 14 days, the project's scratch, and runner images.

## SWEEP-1 Idle Tools the Project Doesn't Name Go

A sweep removes an installed tool that has been unused for more than 14 days and that the project's `reprobit.toml` doesn't name, and keeps the project's tools and its recently used step cache.

Given a project set up with compiler `fake-cc` and built once, and a separately installed tool `spare`
And both installs unused for 30 days
When `rbit setup` runs in the project
Then `spare` is no longer installed
And `fake-cc` is still installed, and the next build reuses its cached step

## SWEEP-2 A Use Keeps a Tool

Resolving a tool's command counts as a use of that tool.

Given an installed tool `spare` that has been unused for 30 days
When `rbit tool which spare cc` runs, and then `rbit setup` runs in a project that doesn't name `spare`
Then `spare` is still installed

## SWEEP-3 One Sweep a Day

Only the first writing command in a 24-hour window sweeps, so a busy agent pays the cost once.

Given a sweep that ran within the last 24 hours
And an installed tool `spare` that has been unused for 30 days and that the project doesn't name
When `rbit setup` runs
Then `spare` is still installed

## SWEEP-4 Turning the Sweep Off

`REPROBIT_AUTO_GC=off` turns the sweep off, for a CI cache or a shared tool home that another process manages.

Given an installed tool `spare` that has been unused for 30 days and that the project doesn't name
When `rbit setup` runs with `REPROBIT_AUTO_GC=off`
Then `spare` is still installed
