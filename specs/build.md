# Build

`rbit build` runs a project's steps in a stage that shows the compiler fixed paths, and reuses
a step's outputs when nothing it depends on changed. A step that never ends, two builds that
share one stage, and a cache hit from a different setup each give a build that cannot be trusted.

## BUILD-1 A Step That Runs Too Long Is Stopped

A step whose program runs longer than its `timeout` seconds, 600 by default, is stopped, and the build fails with an error that names the step and the limit.

Given a step whose program never exits and `timeout = 1`
When `rbit --json build` runs
Then it exits 2 within a few seconds with an error that names the step and says it ran longer than 1 second

## BUILD-2 A Contained Step's Container Stops With It

A step that runs in a container runs it under a name of its own, and a timed-out step stops that container as well as the container client.

Given a project whose runner is `docker`, a container client that never exits, and `timeout = 1`
When `rbit --json build` runs
Then the build fails on the timeout
And the client was asked to kill the container it was asked to run, by the same name

## BUILD-3 One Build at a Time Per Project

Commands that write a project's stage take a lock on its state directory, so a second build waits for the first instead of sharing its stage.

Given two `rbit build` runs started together in one project
When both finish
Then both succeed
And the step of one ran to its end before the step of the other started

## BUILD-4 The Compiler's Paths Key the Step Cache

A step's cache key includes the `[paths]` the compiler sees, so a changed path reruns the step.

Given a project built once
When its `[paths]` change and it builds again
Then the step runs again instead of coming from the cache

## BUILD-5 A Step's Working Directory

A step's `cwd` names the stage directory its program starts in, as a `source/` or `build/` project path; without it, the program starts in the build directory.

Given a step with `cwd = "source/sub"` whose program reads a path relative to that directory
When `rbit --json build` runs
Then the step succeeds

Given a step whose `cwd` is outside `source/` and `build/`
When `rbit --json build` runs
Then it fails with an error that names the step and its `cwd`

## BUILD-6 Headers Behind a Linked Directory Are Staged

Header files the project reaches through a symbolic link to a directory are staged as if they sat in the project, and a link that loops back is staged once.

Given a project whose header sits in a directory reached through a symbolic link, and a link back to the project root
When `rbit --json build` runs a step that reads that header
Then the step succeeds

## BUILD-25 A Nested Project's Files Stay Out of the Build

A directory below the project that holds its own `reprobit.toml` is another project, so the build neither lists, digests nor stages the files under it.

Given a project with a directory `scratch` that holds a `reprobit.toml` and a header no one can read
When `rbit --json build` runs
Then the build succeeds

Given a project with a directory `scratch` that holds a `reprobit.toml` and a header `y.h`
When `rbit --json build` runs a step that reads `${SOURCE}/scratch/y.h`
Then the step fails, because the stage does not hold that header

## BUILD-7 A Step Runs Through the Runner Its Tool Needs

A step whose `program` is `tool-id:command` of a listed tool that does not run on the host runs through the runner that tool's `runs` needs, with that tool's install as the stage's toolchain, so `${TOOLCHAIN}` in the step names that tool's root; a tool that runs on the host runs natively.

Given a project whose compiler runs on the host and whose `[toolchain] tools` lists a second tool with `runs = "linux-x86_64"`, and `runner = "docker"`
When `rbit --json build` runs a step of the first compiler and then a step `program = "second:cc"` with `${TOOLCHAIN}` in its arguments
Then the first step runs natively and no container starts for it
And the second step runs in a container that mounts the second tool's install as the toolchain
And its arguments name `${TOOLCHAIN}` as that mount

## BUILD-8 A Step's Deadline Covers What It Holds Open

A step's `timeout` also covers any process that keeps the step's output open after the step's program exits, so a program that leaves a background child behind still ends the build at the limit with the timeout error.

Given a step whose program starts a background `sleep 30` that inherits its output and exits 0, and `timeout = 2`
When `rbit --json build` runs
Then it exits 2 within a few seconds with an error that names the step

## BUILD-9 A Vanished Container Is Retried Once

A contained step runs its container without `--rm`; when the container client exits 125 or 137 and `inspect` of the container's name then fails, the container vanished and the step runs again once under a new name within what is left of its `timeout`, and a second vanish fails the build with an error that names the step and the container.

Given a project whose runner is `docker` and a container client that exits 137 on `run` while `inspect` of that name fails
When `rbit --json build` runs
Then the client was asked to `run` exactly twice, under two names
And the build exits 2 with an error that names the step and the container of the second run

Given a container client whose first `run` exits 137 with `inspect` failing, and whose later `run` calls succeed
When `rbit --json build` runs
Then the client was asked to `run` exactly twice

Given a container client that exits 137 on `run` while `inspect` of that name succeeds
When `rbit --json build` runs
Then the client was asked to `run` once
And the build exits 2 with the step's failure
And the client was asked to `rm -f` that container

## BUILD-10 No Container Outlives Its Step

A contained step's container is removed by `rbit` on every path: after any exit of the container client, after a timeout kill, and on a failed step.

Given a container client that exits 1 on `run`, and one that never exits with `timeout = 1`
When `rbit --json build` runs for each
Then the client was asked to `rm -f` the container it was asked to `run`, by the same name

## BUILD-11 Preparing the Container Image Is Bounded

Before a Win32 compiler's first contained step, `image inspect` of the Wine image may take 15 seconds and building the image may take `[toolchain] image-timeout` seconds, else `REPROBIT_IMAGE_TIMEOUT` seconds, else 600; past either limit the client is stopped and the build fails with an error that names the limit.

Given a project whose Win32 compiler runs in `docker`, a client whose `image inspect` fails and whose `build` never exits, and `image-timeout = 1`
When `rbit --json build` runs
Then it exits 2 within a few seconds, before any `run`

Given a client whose `image inspect` never exits
When `rbit --json build` runs
Then it exits 2 within 15 seconds and a few more, before any `run`

Given the same client with no `image-timeout`, and `REPROBIT_IMAGE_TIMEOUT=1`
When `rbit --json build` runs
Then it exits 2 within a few seconds, before any `run`
And with `image-timeout = 1` and `REPROBIT_IMAGE_TIMEOUT=600` it also does

## BUILD-20 POSIX Roots for a Win32 Compiler in a Container

A project whose `[paths]` are all POSIX paths gives a Win32 compiler in a container exactly those strings as its working directory and as `${SOURCE}`, `${BUILD}`, `${TOOLCHAIN}` and `${TEMP}`, with the stage and the toolchain placed at those literal paths and `z:` mapped to `/`.

Given a project with `runner = "docker"`, `runs = "windows"`, and `[paths]` of `/Users/me/game`, `/Users/me/game/build`, `/opt/cc` and `/tmp`, and a step with `cwd = "source"` and `args = ["-I${SOURCE}/include", "-o", "${BUILD}/x.o", "src/x.c"]`
When `rbit build` runs against a container client that records its command line
Then the container is started with the stage extracted at `/`, the toolchain mounted at `/opt/cc`, and `z:` linked to `/`
And the working directory the compiler starts in is `/Users/me/game`
And the program is `/opt/cc/cc.exe` and its arguments are exactly `-I/Users/me/game/include`, `-o`, `/Users/me/game/build/x.o`, `src/x.c`

## BUILD-21 Roots on Different Drive Letters

A Win32 compiler's `[paths]` may use a different drive letter for each root, and every letter used is mapped to the stage.

Given a project with `runner = "docker"`, `runs = "windows"`, and `[paths]` of `S:\src`, `B:\out`, `T:\tc` and `T:\tmp`
When `rbit build` runs against a container client that records its command line
Then the container links `s:`, `b:` and `t:` to the stage
And the compiler's arguments spell `${SOURCE}` as `S:\src` and `${BUILD}` as `B:\out`

## BUILD-22 Default Spellings Do Not Change

A project without `[paths]` runs a Win32 compiler in a container exactly as before: the stage mounted at `/r`, the toolchain at `/r/toolchain`, and `r:` linked to it.

Given a project with `runner = "docker"`, `runs = "windows"`, and no `[paths]`
When `rbit build` runs against a container client that records its command line
Then the container's launch script and mounts are those of the stage at `/r` with the `r:` link
And `${SOURCE}` is spelled `R:\source`

## BUILD-23 Mixed or Unusable Roots Are Refused

`[paths]` for a Win32 compiler must be all DOS paths or all POSIX paths, a POSIX root must lie below a directory the container leaves to the stage, and POSIX roots are accepted only in a container; a project that breaks one fails before any step runs, with an error that names the problem.

Given a Win32 project whose `[paths]` mix `R:\source` with `/build`
When `rbit build` runs
Then it fails with an error that says the paths must be all DOS or all POSIX

Given a Win32 project whose POSIX roots include `/etc/x` or `/wine`
When `rbit build` runs
Then it fails with an error that names the reserved directory

## BUILD-24 A Build Root Inside the Source Root

A build or temp root may lie inside the source root, so a step started in the source root can write `build/…` relative paths; staging sources does not delete either.

Given `[paths]` of `/work/src`, `/work/src/build` and a temp root of `/work/src/tmp`
When `rbit build` stages the project
Then the build and temp directories exist in the stage after the sources are copied

## BUILD-26 Containers of a Dead `rbit` Are Removed

A container named `reprobit-<pid>-<n>` is left behind when its `rbit` is killed mid-step. Before a build's first contained step, `rbit` lists the containers whose names start `reprobit-` (`ps -a --filter name=^reprobit- --format {{.Names}}`) and removes (`rm -f`) each whose pid names no live process on this host; a container of a live process is left alone. Only `kill`'s "No such process" marks a pid dead; a pid `kill -0` may not signal counts as live. The listing may take 15 seconds; a failed or stopped sweep never fails the build, and a sweep that works prints nothing.

Given a container client whose `ps` lists `reprobit-999999-0` and `reprobit-<pid of a live process>-0`
When `rbit --json build` runs
Then the client was asked to `rm -f reprobit-999999-0`
And it was not asked to `rm -f` the live process's container

Given a container client whose `ps` lists `reprobit-1-0`, and pid 1 a live process that `kill -0` may not signal ("Operation not permitted"), as a sandboxed `rbit` sees every process it did not start
When `rbit --json build` runs
Then the client was not asked to `rm -f reprobit-1-0`

Given a container client whose `ps` exits 1
When `rbit --json build` runs
Then the client was asked to `run` the step and the build succeeds
