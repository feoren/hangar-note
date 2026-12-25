---
title: "ADR 0054: One local check for all platforms"
type: decision
status: accepted
superseded_by:
tags: [ci, checks, docker, linux, macos]
sources: []
created: 2026-12-25
updated: 2026-12-25
---

# ADR 0054: One local check for all platforms

## Context
The check suite ran locally on Windows only. The CI run of 0.11.0 then failed on Linux and macOS on
lints that Windows does not raise, after the push ([[release-process]]).

## Options
| Option | For | Against |
| --- | --- | --- |
| Push and let CI find it | nothing to build | every finding costs a red run and a further push |
| WSL | no Docker | a machine of its own to keep in step with CI by hand |
| Docker container (chosen) | described in one file, tests compare it with the workflow | needs Docker and about 10 GB |

## Decision
- **Command:** `py -3 tools/check_all.py`, with `--only windows` or `--only linux`. The checks on
  Windows run in the project's folder, those for Linux and macOS in a container
  (`tools/check/Dockerfile`, `tools/check/linux.sh`), both at the same time, each with a third of the
  processor's threads.
- **macOS:** clippy for `aarch64-apple-darwin` with a stand-in C compiler. Lints need no linked C
  code; Apple's SDK may not leave a Mac. No macOS test runs, and the command says so at its end.
- **Isolation:** the container gets the files git tracks or would add as a stream, never an ignored
  one, and mounts no folder of the machine. It runs as a normal user.
- **Same as CI:** `tools/test_check_all.py` reads every `run` line of the job `check`: a command that
  is neither known setup nor run here fails the test, as does a missing Linux package.
- **No false success:** a step that never reports, a file that could not be sent and a container that
  ends badly count as failed. The files get new times in the container, so Cargo never takes a
  result of older code from the cache. Files not in git yet are named at the end.
- **The container is not trusted:** it may only report the steps `linux.sh` names, so it cannot
  choose where a log is written.

## Consequences
- Measured on 2026-12-25 (24 threads): 639 s with an empty container cache, 338 s with a filled one.
- CI stays the proof: Windows Server, Ubuntu's own library versions (the container is Debian 12),
  macOS tests and the Linux bundles are not covered here.
- Rust in the container is the newest stable, as in CI. On Windows the installed Rust, LLVM, Python
  and `node_modules` are used as they are; only the container installs the packages afresh.
- One run at a time; a second one stops while the first one's container is there.
