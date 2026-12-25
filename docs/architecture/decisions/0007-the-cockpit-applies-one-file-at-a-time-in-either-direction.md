# 0007. The cockpit applies, one file at a time, in either direction

**Status:** Accepted · **Scope:** presentation layer and the write path (`src/cockpit`, `src/plan.rs`, `src/cli.rs`) · **Decision:** the cockpit stays additive and TTY-only, and is no longer read-only: a person can read a file's content diff there and apply any row alone, in the run's direction or against it, after confirming a stated number.

This supersedes [ADR 0003](0003-interactive-tui-as-an-additive-tty-only-layer.md).
Its first half, where the boundary between the two renderers sits, is kept unchanged.
Its second half, that the cockpit never writes, was deferred there as "cheap to relax later", on the condition that parity stopped being the only thing holding the write path.

## Context

The preview answered "what would this run do" and nothing else.
Deciding whether to sync meant leaving it, diffing files by hand, then running the whole direction with `--apply`, which takes every change or none.
After switching machines that is the wrong unit: a few files should go one way, a few the other, and one should be kept as it is.

## Decision

```
  cli::sync
    |
    +-- a preview (not --apply, not --quiet, not --yes)
    +-- tui_enabled (stdin and stdout are terminals, TERM usable,
    |                not CI, not DOTSYNC_NO_TUI, not --no-tui)
    v
  cockpit ---- key ----> app (pure state) ---- Effect::Apply ----> session
     ^                                                               |
     |                                                               v
     +----------- a fresh snapshot, and a tile saying what happened -+
   otherwise
    `-> run::Run -> plain lines, unchanged
```

- **Additive and TTY-only, as before.** A pipe, a redirect, `CI`, `TERM=dumb`, `--no-tui`, `--quiet`, `--yes` and `--apply` all run as plain lines. `--apply` never opens the cockpit: an unattended run must not depend on a screen.
- **A row is the unit.** `space` ticks rows; `a` applies the ticked rows, or the row under the cursor; `A` applies every row. In a run's Changes view `r` applies a row against the run's direction, which keeps the destination's version. In the Drift view `p` and `l` send a row as a push or a pull.
- **Nothing is written without `y`.** Every apply opens a confirmation stating how many files go which way; any other key cancels and says nothing was written.
- **A file's diff is one key away.** The pane beside or below the list follows the cursor with the unified diff of what would change; `enter` gives it the whole body.
- **One write path for a selection.** `plan::apply_rows` copies, removes and backs up file by file through the same `transfer` functions a whole run uses. A pull backs up each file it overwrites first, under the same folder layout a whole pull leaves, and a mapping's hooks run for the files of it that changed.
- **The same selection exists headless.** `dotsync push <path>…` and `dotsync pull <path>…` narrow a run to files or folders, so a script applies what a person can.
- **The app's state is pure.** A key returns an effect; the loop that owns the session carries it out and hands back a fresh snapshot. The screen is tested by pressing keys and reading frames, and the writes by reading the filesystem.

## Alternatives considered

- **Keep the cockpit read-only and add only path arguments to `push` and `pull`.** The headless half is needed anyway, and it shipped. Alone it still makes reviewing a two-step, quit-and-retype loop, which is the cost this decision removes.
- **Apply without a confirmation, since the person pressed a key.** One keystroke overwriting a file is too cheap for a tool whose pull replaces live configuration.
- **A three-way merge inside the cockpit for a conflict.** That is an editor's job. A conflict is shown as one, with its diff, and the person picks a side or edits the file.

## Consequences

- **Easy:** syncing a subset in both directions in one sitting, with the content in view.
- **Harder:** the cockpit is no longer a pure function of one snapshot. It is a pure function of the latest snapshot, and every apply ends in a new read.
- **New obligation:** a selection's write path has its own tests, since the parity harness only holds whole runs.
- **Open:** a whole run started from the cockpit still applies file by file, not through the mapping-level transfer `--apply` uses. They write the same files; if they are ever shown to differ, the cockpit's `A` should call the whole-run path. Settled by [ADR 0015](0015-a-run-applies-its-rows-and-nothing-else-writes.md): `--apply` applies the rows too.

## References

- [ADR 0003](0003-interactive-tui-as-an-additive-tty-only-layer.md), superseded by this record.
- [ADR 0004](0004-resolve-the-layout-per-frame-from-content-and-viewport.md) and [ADR 0005](0005-show-mappings-by-scope-not-by-repeated-root.md), which still govern the layout and the mappings table.
- Explainer: [`docs/architecture/tui-cockpit.md`](../tui-cockpit.md).
