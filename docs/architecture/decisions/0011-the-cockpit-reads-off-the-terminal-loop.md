# 0011. The cockpit reads off the terminal loop

**Status:** Accepted · **Scope:** `src/cockpit` (the loop, the reader, the app's diff cache) · **Decision:** the cockpit opens its screen before anything is read; every read, a snapshot or a file's content difference, runs on one worker thread the loop owns, and comes back as a value the loop hands to the app.

This builds on [ADR 0007](0007-the-cockpit-applies-one-file-at-a-time-in-either-direction.md), whose rule that the app's state is pure it keeps: the app still holds no thread, no channel and no file handle.

## Context

The loop used to compute the first snapshot before it opened the terminal, and every later one in place of handling keys.
For `status` that snapshot is the drift read, which walks both sides of every mapping and asks git about the mirror.
On a real configuration it took about three seconds, during which the terminal showed nothing.
`f` adds a network fetch to it, during which no key, not even `q`, was answered.

The content difference of the row under the cursor was computed inside the draw, on the first frame it was shown.
One large, heavily changed file froze the cursor for as long as the diff took, since `similar` runs without a deadline.

## Decision

```
  terminal loop                         reader thread
  -------------                         -------------
  open the screen; the list says loading
  ask: Read { generation, fetch }  ---->  session.snapshot(fetch)
  keys answered; q quits at once
  land: replace / fail          <----  Done::Read { generation, result }

  the cursor wants a diff:
  ask: Diff(DiffAsk)               ---->  textdiff::file_diff
  wait up to 40 ms, then draw
  the pane says loading meanwhile
  land: diff_ready              <----  Done::Diff { ask, diff }
```

- **The screen opens first.** The app starts from a snapshot the session builds without reading, holding the configuration's own facts, and says *loading* the way it already did during a refresh.
- **One worker thread, never joined.** A person who quits during a slow fetch leaves at once; the process ending stops the thread.
- **The newest ask wins.** The reader answers the newest of what is waiting: of several reads the newest, which fetches if any of them asked to, and a read outdates every diff asked before it. The loop numbers its reads and drops an answer to any but the last; the app numbers its snapshots and drops a diff read against an earlier one.
- **No key acts on rows about to be replaced.** While a read is in flight the app answers only `q` and the keys that close an overlay.
- **Drawing reads nothing.** The app's diff cache holds finished differences and the one it has asked for. A row whose difference has not arrived shows its `diff` label with the word *loading*, the same word the list's count slot uses. The loop waits briefly for a difference it has just asked for, so a file of ordinary size never flashes it.
- **A failure is never an empty list.** A first read that fails shows the failed panel with `R retry`, and is still the error the command exits with if the person leaves before any read lands. A reader that stopped is a failure with that cause.

## Alternatives considered

- **An async runtime.** It brings an executor and a second idiom for one background job at a time; a thread and two channels say the same thing in the standard library.
- **A thread per read.** Reads would race, and the newest would have to win by its number anyway; one thread answering the newest ask gives that order for free.
- **A spinner that moves.** The design system specifies spinner frames, one per tick; neither the token set this repository vendors nor the shared panel state has them yet, so the word stands alone until both do.

## Consequences

- **Easy:** the screen appears at once and stays responsive through a fetch, a refresh, and the read after an apply.
- **Harder:** a test that reads a frame lands the cursor's difference first, as the loop would; drawing without doing so shows the loading line.
- **New obligation:** any new read the cockpit shows goes through the reader and lands as a value, never inside `render`.
- **Open:** a moving spinner, once the token set and the shared panel state carry its frames.

## References

- Tracking issue: [#33](https://github.com/dsaenztagarro/dotsync/issues/33).
- [ADR 0007](0007-the-cockpit-applies-one-file-at-a-time-in-either-direction.md), the pure-state rule this keeps.
- Explainer: [`docs/architecture/tui-cockpit.md`](../tui-cockpit.md).
