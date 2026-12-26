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
dotsync push|pull [PATHS]... [--json] [-a] [-y] [-q] [-v] [--diff-content] [--force-hooks] [--no-tui] [-c PATH]
dotsync watch     [-q] [-v] [--no-tui] [-c PATH]
dotsync setup     [--source PATH] [-c PATH]
dotsync palette   [--json]
```

- **`status` is the one read.** In a pipe it prints one line a file the two sides disagree on and one a mirror repository, which is what `drift` printed. `drift` and `mappings` are usage errors.
- **`status` exits `0` whenever it could read.** `--exit-code` asks for the answer `drift` gave: `0` the sides agree, `3` they differ and each file leans to a push or to a pull, `4` at least one file needs a direction. A read that could not compare the sides exits `1` with or without the flag. This is what kept the fork open: the cockpit and the pipe now exit alike unless a script asks otherwise.
- **`status` takes no `--verbose`,** which had sections to add only while a piped `status` printed the configuration.
- **`push` and `pull` take no `--fetch`,** which only their cockpit preview read; `status` keeps it. `--diff-content` beside `--quiet`, and `--no-tui` beside `--json` or `--exit-code`, would each be read by nothing and are usage errors, as [ADR 0015](0015-a-run-applies-its-rows-and-nothing-else-writes.md) rules.

### The JSON contract

`--json` on `status`, `push` and `pull` prints one JSON document on one line. The keys below are the contract; a key may be added, and none is renamed or removed without a record.

| Command | Top-level keys |
| --- | --- |
| `status --json` | `drift`, `repositories`, `caveats`, `mappings`, `configuration` |
| `push --json`, `pull --json` | `direction`, `rows`, `skipped`, `hooks` |
| the same with `--apply --yes` | `direction`, `written`, `removed`, `failed`, `skipped`, `hooks`, `backup` |
| a failure, on stderr | `error`, `file`, `next` |

- **A pair of paths is `machine` and `mirror` in every document,** both expanded, written by one serializer. No document names a side by the direction of a run, so a path read from one is the same key in the next. A side with no counterpart is `null`, and a mapping's side that names an unset variable stays as written.
- **`status`:** `drift` is the rows (`lean`, `held_by`, `reason` and the pair), `repositories` each git repository the mirror lives in (`root`, `branch`, `upstream`, `ahead`, `behind`, `dirty`), `caveats` the lines a person is shown before trusting the read, a remote a `--fetch` could not reach among them, `mappings` each mapping (the pair, `force`, `only`, `ignore`, `hooks`), and `configuration` the files it was read from, the backups folder and the variables the mappings name.
- **A mapping in `status` does not say whether it is invalid.** Validity belongs to a direction, and `status` reads both; the `skipped` of a `push` or a `pull` says it for its own.
- **A preview:** `rows` is what an apply would change (`kind`, `orphan` and the pair), in the order the plain preview lists them, and `hooks` the commands it would run.
- **An apply:** `written` and `removed` are the pairs of the rows it applied, each row's own, `failed` each row that was not applied, as its pair and its `error`, `hooks` each command with whether it `succeeded` and its `stderr`, and `backup` the folder holding what a pull replaced, or `null`.
- **`skipped`** is each mapping the run left out as invalid, as its pair with the `reason` and the `fix`, in a preview and in an apply.
- **stdout holds the document and nothing else; stderr holds everything else.** A failure is one JSON object on stderr: `error` is the reason, `file` the file to edit or the path that could not be read, or `null`, and `next` the command that gets past it, quoted so that it runs as pasted, or `null` when the reason names an edit and no command. Both are read from the error's own fields, never recovered from its message.
- **A document can come with a failure.** An apply that wrote some rows and failed others, and a `status` that could not compare, each print their document, which says what happened, and the failure object beside it.
- **`--json` never opens the cockpit and never asks.** `--apply --json` without `--yes` is a usage error, since nothing could confirm it. `--quiet`, `--verbose`, `--diff-content` and `--no-tui` arrange the other faces and are refused beside `--json`.
- **A usage error is the argument parser's**: exit `2` and prose on stderr, before any face is chosen.

### Exit codes

| Code | Meaning |
| --- | --- |
| `0` | Everything asked for happened; `status` could read both sides. |
| `1` | It could not start, a file or a hook failed, or every mapping was skipped; `status` could not compare the two sides. |
| `2` | The command line is not one dotsync accepts. |
| `3` | `status --exit-code`: the sides differ, and no file needs a person: each leans to a push or to a pull. |
| `4` | `status --exit-code`: at least one file needs a direction picked. |

`dotsync --help` lists them.

**Exit `0` means everything asked for happened, on every headless face;** the cockpit, which a person watches, always exits `0`. A row that could not be written, a hook that failed, and a read that could not compare are each exit `1`, decided in the one function a read and a run both return through. An apply in which every mapping was skipped as invalid is exit `1` too: nothing it was asked to do happened. One in which some were skipped and the rest succeeded is exit `0`, and `skipped` says which. A run that failed rows used to exit `0`. The plain lines are unchanged: they already say what failed, so the plain face adds nothing to stderr, and only the code differs.

### One face a run

```
arguments + terminal --> Face --+--> Cockpit   the screen
                                +--> Lines     the plain lines, a contract
                                +--> Json      one document on stdout
                                |
              a failure  <------+    shaped by the same Face, in one function
```

The face is picked once, in `main`, by a function of the arguments and of whether each end is a terminal, and is the only thing that opens the cockpit, chooses the document over the lines, and shapes a failure. `setup` fails through the same function. Each document is built from the values the plain lines and the cockpit already draw: the engine still renders nothing.

### No MCP server

Deferred, deliberately. Every agent that drives dotsync today has a shell, and reaches all of it through the three verbs above. A server would be a second surface over the one write path ([ADR 0015](0015-a-run-applies-its-rows-and-nothing-else-writes.md)) and would bring an async runtime into a synchronous binary.

It reopens when a client without a shell needs to drive dotsync. It would then be a thin adapter: each tool one of these verbs, each result its document, with no logic of its own.

### A read is no longer its own verb

The shared design system rules that every read a screen shows is also a verb. dotsync departs from it: the cockpit's three views are one verb, and each is a key of its document. The rule's purpose holds, since nothing the screen shows is out of a program's reach; what goes is a verb per view, each loading the configuration and reading the sides again to answer a part of one question.

## Alternatives considered

- **Add `--json` only where it was missing,** keeping `drift` and `mappings`. Smaller, but a program would make three reads for one screen, and a piped `status` would still print what no reader was found for.
- **`status` always answers `0`, `3` or `4`.** One flag fewer, and a terminal `status` that exits `0` beside a piped one that exits `3`, or a bare `dotsync` in a shell prompt that reads as a failure whenever a file drifted.
- **A JSON error for a usage error too.** It needs the arguments parsed twice, once to learn whether `--json` was meant, for a mistake a program makes once while it is being written.
- **Exit `1` for a failed row under `--json` only.** The same run would exit differently by face.
- **`src` and `dest` in a run's document.** They are the run's own words, and they swap with its direction, so a program would carry a path from `status` to `push` under a different key each way.
- **`invalid` on a `status` mapping.** It is computed for one direction, and said of a two-way read it calls a mapping invalid that the other direction applies.
- **Prompt on stderr for `--apply --json`.** A program has nobody to answer it.
- **An MCP server now.** See above.

## Consequences

- **Easier:** a program reads one document to know everything the cockpit shows, and applies one file by passing a path it read there.
- **Easier:** a script gates on `dotsync status --exit-code`, and `dotsync` in a pipe is useful without a flag.
- **Harder:** a script calling `drift` or `mappings` stops with a usage error. `status` replaces `drift`, with `--exit-code` for its answer; `status --json` holds the mappings.
- **Harder:** a script that ignored a failed row or hook because the run exited `0` now stops on exit `1`.
- **Harder:** a piped `status` no longer prints the options and the mappings. `push -v` prints those sections, and `status --json` holds them.
- **Parity:** the harness no longer compares `status`, whose piped lines depart from the earlier versions on purpose. The plain lines of `push` and `pull` are unchanged.
- **Obligation:** a new read the cockpit shows becomes a key of `status --json`, and [the agents guide](../../guides/agents.md) follows.

## References

- Issue [#52](https://github.com/dsaenztagarro/dotsync/issues/52), under [#50](https://github.com/dsaenztagarro/dotsync/issues/50).
- [ADR 0016](0016-no-command-is-status-and-the-surface-names-nothing-twice.md), whose open fork this closes and whose verb list this replaces.
- [ADR 0015](0015-a-run-applies-its-rows-and-nothing-else-writes.md), the one write path every face applies through.
- [ADR 0007](0007-the-cockpit-applies-one-file-at-a-time-in-either-direction.md), which says where the cockpit never opens; `--json` and `--exit-code` join that list.
- Explainer: [drift](../drift.md). Guides: [the command line](../../guides/command-line.md), [driving dotsync from an agent](../../guides/agents.md).
