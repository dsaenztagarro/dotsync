# 0016. No command is `status`, and the surface names nothing twice

**Status:** Accepted; the `drift` and `mappings` verbs, and what a piped `status` prints, superseded by [0017](0017-status-is-the-one-read-and-every-answer-has-a-json-face.md) · **Scope:** `src/cli.rs`, `src/run.rs` (`Options`) · **Decision:** `dotsync` with no command runs `status`, on a terminal and off it, and every verb and flag that restated another is removed.

This records where the command line departs from the earlier versions on purpose. The verbs and flags were inherited whole from the Ruby and Go versions; the plain lines a remaining verb prints, and what a run writes, stay the contract they were.

## Context

The cockpit became the tool's main surface once it applied in either direction ([ADR 0007](0007-the-cockpit-applies-one-file-at-a-time-in-either-direction.md)) through the one write path ([ADR 0015](0015-a-run-applies-its-rows-and-nothing-else-writes.md)). Reaching it still took a verb, and `dotsync` alone printed usage.

The surface around it said several things twice. `diff` was `push` without `--apply`, which previews by default. `--dry-run` restated that default. Six flags each switched one section of the plain output on or the others off, where `-v` prints every section and `mappings` is a verb. `init` was `setup` under its older name. `status` took `--quiet`, which changed nothing it prints.

Terminal tools answer a bare command in three ways:

| The tool is | For example | With no command it |
| --- | --- | --- |
| a screen | k9s, lazygit, tig, btop, yazi | opens the screen, with a few verbs beside it for scripts |
| a command line with a safe read | jj (`log`), taskwarrior (`next`), systemctl (`list-units`) | runs that named read, and prints it plainly into a pipe |
| a command line with no default | git, gh, cargo, chezmoi | prints usage |

The second is the *default command* pattern, named as a setting by jj (`ui.default-command`) and Taskwarrior (`default.command`), and documented by systemctl as `list-units` being its default command.

dotsync has the second shape: a named read that writes nothing until a person confirms, with a plain face already defined for a pipe.

## Decision

```
dotsync [-c PATH] [--fetch] [--no-tui] [-v]      is  dotsync status ...
dotsync status
dotsync push|pull [PATHS]... [-a] [-y] [-q] [-v] [--diff-content] [--force-hooks] [--fetch] [-c PATH] [--no-tui]
dotsync drift     [--json] [--fetch] [-c PATH]
dotsync mappings  [--json] [-c PATH]
dotsync watch     [-q] [-v] [-c PATH] [--no-tui]
dotsync setup     [--source PATH] [-c PATH]
dotsync palette   [--json]
```

- **No command is `status`, with one rule.** It takes `status`'s flags, opens the cockpit where `status` would, and prints what `status` prints where it would not. A flag ahead of a verb is a usage error, so a flag is always read by the verb it follows.
- **`status` keeps its name.** The cockpit's header and the line it leaves in the scrollback name it, and a script can say which read it means.
- **Removed:** the `diff` verb; the `init` alias; `--dry-run`; `--legend`, `--show-mappings`, `--show-env`, `--show-options`, `--only-config`, `--only-mappings`; `--quiet` on `status`. Each is a usage error, as [ADR 0015](0015-a-run-applies-its-rows-and-nothing-else-writes.md) rules for a flag that does nothing.
- **The plain sections have two settings.** A run prints its differences, and `-v` adds every other section. `status` prints the options and the mappings, and `-v` adds the rest.
- **Every verb reports a configuration it cannot load the same way**: the labelled block at a terminal, the plain line elsewhere. `drift` and `watch` printed the plain line everywhere.

## Alternatives considered

- **Print usage into a pipe, open the cockpit at a terminal.** Safer for a script that calls `dotsync` by mistake, but the terminal gate would then pick between two commands, not two faces of one.
- **Drop `status` too, leaving the bare command as the only way in.** One verb fewer, and nothing to name the read in a script, a header or a guide.
- **Fold `drift` into `status`'s plain face**, so a piped `status` prints the drift lines and answers with drift's exit codes. Left open: it removes one more verb and makes the two faces of `status` the same read, but `status` at a terminal would then exit 0 where the same command piped exits 3 or 4. It reopens if the configuration-and-mappings output of a piped `status` turns out to have no reader.
- **Keep the section flags.** Each is small, but six flags to compose what `-v` and `mappings` already print is most of the help text of `push` and `pull`.

## Consequences

- **Easier:** the first thing typed is the tool's name, and a new machine with no configuration lands on the setup screen, not on usage.
- **Easier:** `push --help` lists what changes a run, not how to arrange its output.
- **Harder:** a script calling `diff`, `init` or a removed flag stops with a usage error. `push` replaces `diff`, `setup` replaces `init`, and `-v` replaces the section flags.
- **Harder:** one section alone can no longer be printed; `mappings` covers the mappings, and the variables come only with `-v`.
- **Parity:** the harness's scenario for `diff` with section flags is gone, since the oracle and this checkout no longer share those arguments; `push -v` covers the same sections.

## References

- Issue [#48](https://github.com/dsaenztagarro/dotsync/issues/48).
- The default command pattern: jj, [Default command](https://docs.jj-vcs.dev/latest/config/#default-command); Taskwarrior, `default.command` in [taskrc(5)](https://github.com/GothenburgBitFactory/taskwarrior/blob/develop/doc/man/taskrc.5.in); systemd, `list-units` in [systemctl(1)](https://www.freedesktop.org/software/systemd/man/latest/systemctl.html).
- [ADR 0007](0007-the-cockpit-applies-one-file-at-a-time-in-either-direction.md), which says where the cockpit never opens, unchanged here.
- [ADR 0015](0015-a-run-applies-its-rows-and-nothing-else-writes.md), whose rule on flags this applies.
- Explainer: [the cockpit](../tui-cockpit.md). Guide: [the command line](../../guides/command-line.md).
