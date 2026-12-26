# 0017. `status` is the one read, and every answer has a JSON face

**Status:** Accepted · **Scope:** `src/cli.rs`, `src/run.rs` · **Decision:** `status` holds every read, as the drift lines in a pipe and as one document under `--json`; `push` and `pull` answer a preview and an apply as one document each; `drift` and `mappings` are removed, and an MCP server is deferred.

This closes the fork [ADR 0016](0016-no-command-is-status-and-the-surface-names-nothing-twice.md) left open, states the contract a program driving dotsync can rely on, and records two things that are deliberate and would otherwise read as omissions: there is no MCP server, and a read the screen shows is no longer its own verb.

## Context

`status` had two faces that were different reads. At a terminal it opened the cockpit on the drift. In a pipe it printed the options and the mappings, which nothing was known to read, while the drift a script wants was behind a second verb. `drift` and `mappings` each restated one view of the cockpit, and the third view, the configuration, had no plain face at all.

Only `drift`, `mappings` and `palette` answered in JSON. A run's rows, and what an apply wrote, were prose a program had to scrape, and a failure was prose on stderr.

The programs that drive dotsync today are agents and scripts with a shell. The conventions those share are narrow: one JSON document on stdout and everything else on stderr, exit codes that are stable and documented, no prompt, a preview before a write, and a failure that names the command to run next.

## Decision

```
dotsync status [--json] [--exit-code] [--fetch] [--no-tui] [-c PATH]      and dotsync alone
dotsync push|pull [PATHS]... [--json] [-a] [-y] [-q] [-v] [--diff-content] [--force-hooks] [--fetch] [--no-tui] [-c PATH]
dotsync watch     [-q] [-v] [--no-tui] [-c PATH]
dotsync setup     [--source PATH] [-c PATH]
dotsync palette   [--json]
```

- **`status` is the one read.** In a pipe it prints one line a file the two sides disagree on and one a mirror repository, which is what `drift` printed. `drift` and `mappings` are usage errors.
- **`status` exits `0` whenever it could read.** `--exit-code` asks for the answer `drift` gave: `0` the sides agree, `3` they differ and every file leans one way, `4` at least one file needs a direction. A read that could not compare the sides exits `1` with or without the flag. This is what kept the fork open: the cockpit and the pipe now exit alike unless a script asks otherwise.
- **`status` takes no `--verbose`,** which had sections to add only while a piped `status` printed the configuration.

### The JSON contract

`--json` on `status`, `push` and `pull` prints one JSON document on one line. The keys below are the contract; a key may be added, and none is renamed or removed without a record.

| Command | Top-level keys |
| --- | --- |
| `status --json` | `drift`, `repositories`, `caveats`, `mappings`, `configuration` |
| `push --json`, `pull --json` | `direction`, `rows`, `skipped`, `hooks` |
| the same with `--apply --yes` | `direction`, `written`, `removed`, `failed`, `skipped`, `hooks`, `backup` |
| a failure, on stderr | `error`, `next` |

- **`status`:** `drift` is the rows (`lean`, `held_by`, `machine`, `mirror`, `reason`), `repositories` each git repository the mirror lives in (`root`, `branch`, `upstream`, `ahead`, `behind`, `dirty`), `caveats` the lines a person is shown before trusting the read, `mappings` each mapping as the Mappings view holds it, with `invalid` the reason it is skipped or `null`, and `configuration` the files it was read from, the backups folder and the variables the mappings name.
- **A preview:** `rows` is what an apply would change (`kind`, `path`, `src`, `dest`, `orphan`), in the order the plain preview lists them, and `hooks` the commands it would run.
- **An apply:** `written` and `removed` are the paths as the plain lines print them, `failed` each row that was not applied with its `error`, `hooks` each command with whether it `succeeded` and its `stderr`, and `backup` the folder holding what a pull replaced, or `null`.
- **`skipped`** is each mapping the run left out as invalid, with the `reason` and the `fix`, in a preview and in an apply.
- **stdout holds the document and nothing else; stderr holds everything else.** A failure is one JSON object on stderr: `error` is the reason, and `next` the command that gets past it, or `null` when the reason names an edit and no command.
- **`--json` never opens the cockpit and never asks.** `--apply --json` without `--yes` is a usage error, since nothing could confirm it. `--quiet`, `--verbose` and `--diff-content` arrange the plain lines and are refused beside `--json`.
- **A usage error is the argument parser's**: exit `2` and prose on stderr, before any face is chosen.

### Exit codes

| Code | Meaning |
| --- | --- |
| `0` | The command did what was asked; `status` could read both sides. |
| `1` | It could not start or finish; `status` could not compare the two sides. |
| `2` | The command line is not one dotsync accepts. |
| `3` | `status --exit-code`: the sides differ, and every file leans one way. |
| `4` | `status --exit-code`: at least one file needs a direction picked. |

`dotsync --help` lists them. An apply whose rows partly failed exits `0`, as its plain face does, and says so in `failed`.

### One face a run

```
arguments + terminal --> Face --+--> Cockpit   the screen
                                +--> Lines     the plain lines, a contract
                                +--> Json      one document on stdout
                                |
              a failure  <------+    shaped by the same Face, in one function
```

The face is picked once, in `main`, and is the only thing that opens the cockpit, chooses the document over the lines, and shapes a failure. Each document is built from the values the plain lines and the cockpit already draw: the engine still renders nothing.

### No MCP server

Deferred, deliberately. Every agent that drives dotsync today has a shell, and reaches all of it through the three verbs above. A server would be a second surface over the one write path ([ADR 0015](0015-a-run-applies-its-rows-and-nothing-else-writes.md)) and would bring an async runtime into a synchronous binary.

It reopens when a client without a shell needs to drive dotsync. It would then be a thin adapter: each tool one of these verbs, each result its document, with no logic of its own.

### A read is no longer its own verb

The shared design system rules that every read a screen shows is also a verb. dotsync departs from it: the cockpit's three views are one verb, and each is a key of its document. The rule's purpose holds, since nothing the screen shows is out of a program's reach; what goes is a verb per view, each loading the configuration and reading the sides again to answer a part of one question.

## Alternatives considered

- **Add `--json` only where it was missing,** keeping `drift` and `mappings`. Smaller, but a program would make three reads for one screen, and a piped `status` would still print what no reader was found for.
- **`status` always answers `0`, `3` or `4`.** One flag fewer, and a terminal `status` that exits `0` beside a piped one that exits `3`, or a bare `dotsync` in a shell prompt that reads as a failure whenever a file drifted.
- **A JSON error for a usage error too.** It needs the arguments parsed twice, once to learn whether `--json` was meant, for a mistake a program makes once while it is being written.
- **A non-zero exit when an apply partly fails under `--json`.** More convenient for a program, but the same run would then exit differently by face; it belongs to a change of both faces.
- **Prompt on stderr for `--apply --json`.** A program has nobody to answer it.
- **An MCP server now.** See above.

## Consequences

- **Easier:** a program reads one document to know everything the cockpit shows, and applies one file by passing a path it read there.
- **Easier:** a script gates on `dotsync status --exit-code`, and `dotsync` in a pipe is useful without a flag.
- **Harder:** a script calling `drift` or `mappings` stops with a usage error. `status` replaces `drift`, with `--exit-code` for its answer; `status --json` holds the mappings.
- **Harder:** a piped `status` no longer prints the options and the mappings. `push -v` prints those sections, and `status --json` holds them.
- **Parity:** the harness no longer compares `status`, whose piped lines depart from the earlier versions on purpose. The plain lines of `push` and `pull` are unchanged.
- **Obligation:** a new read the cockpit shows becomes a key of `status --json`, and [the agents guide](../../guides/agents.md) follows.
- **Left open:** the exit code of an apply that partly failed, which is `0` on both faces today.

## References

- Issue [#52](https://github.com/dsaenztagarro/dotsync/issues/52), under [#50](https://github.com/dsaenztagarro/dotsync/issues/50).
- [ADR 0016](0016-no-command-is-status-and-the-surface-names-nothing-twice.md), whose open fork this closes and whose verb list this replaces.
- [ADR 0015](0015-a-run-applies-its-rows-and-nothing-else-writes.md), the one write path every face applies through.
- [ADR 0007](0007-the-cockpit-applies-one-file-at-a-time-in-either-direction.md), which says where the cockpit never opens; `--json` and `--exit-code` join that list.
- Explainer: [drift](../drift.md). Guides: [the command line](../../guides/command-line.md), [driving dotsync from an agent](../../guides/agents.md).
