# 0013. The drift read lists rows before the history answers, and remembers its answers

**Status:** Accepted · **Scope:** `src/drift.rs`, `src/history.rs`, `src/cockpit` (the reader and the app) · **Decision:** the drift read classifies every row it can from the two sides and the sync record, and lists the rest as waiting on the mirror's history; a second stage answers those from the history, through one type that remembers each answer for the repository's `HEAD` it was asked at.

[ADR 0008](0008-classify-drift-against-the-last-synced-content.md) classifies a file both sides hold with no sync record by asking whether the mirror's history once held this machine's copy. That rule stands; this records when it is asked and how often.

## Context

On a real configuration, 37 drift rows in a mirror of about 1,500 commits, `dotsync status` showed *loading* for about a second.
The walk of both sides took 0.2 s.
Most of the rest was one `git log --raw` over the paths of the six files that differed with no sync record, 0.38 s on its own, and the list waited for it although the other 31 rows needed nothing from git.
Every read asked again, though the answer changes only when the mirror's `HEAD` moves or the machine's copy changes.

## Decision

The read has two stages, and each part has one owner:

```
drift::read      walk both sides, classify from the record  -> rows, and the ones that wait (Drift::unsettled)
drift::settle    ask History for the ones that wait          -> every row classified
drift::drift     read, then settle                           -> what the verbs print
```

| Part | Owner | What only it does |
|---|---|---|
| which rows wait on the history | `Drift::unsettled`, filled by `drift::read` | lists them, by machine path, under their repository |
| what the history held | `history::History` | asks git and remembers the answer; `repo` keeps only the git plumbing |
| when the cockpit settles | the cockpit's reader thread | settles a read's waiting rows once no other job is asked, and drops them when a newer read is |
| applying a settled drift | `App::settle` | replaces the drift, keeps the cursor on its file and the ticks |

- **A waiting row is a row.** It leans nowhere and says *never synced here; reading the mirror's history* until it is answered, then moves to its lean's place in the list with the cursor kept on the file it was on.
- **An answer is kept by repository, `HEAD` and the content's object id,** in `history.json` beside the sync record. A moved `HEAD` forgets the repository's answers, since a new commit can hold content an old answer said was never held; a changed machine copy has a new object id, so it is asked again. A file that cannot be read is an empty cache, written atomically.
- **`DOTSYNC_NO_CACHE` keeps nothing,** which gives the variable the meaning its name has always promised.
- The plain verbs print the same lines: they read and settle before printing.

## Alternatives considered

- **Keep positive answers across a moved `HEAD`.** A commit once held stays held while history only grows, but a rebased or reset mirror would keep an answer its history no longer supports, and telling the two apart costs a git call per read. The walk after a new commit is paid once.
- **Settle inside the first read, but faster.** The walk is already one `git log` for every path; what remains is git's own cost, and the rows that need nothing from it should not wait for it.
- **Show the rows one by one as the walk of each side finishes.** The two sides are walked in well under the time a person notices; the history is the only wait worth splitting off.

## Consequences

- **Easy:** a second `dotsync status` at the same mirror commit draws every lean as soon as the sides are walked.
- **Harder:** a row can move once after the screen opens, when its lean arrives. The cursor follows the file, so what is selected does not change.
- **New write:** a read, even a preview, now writes `history.json` under the state directory. It is a cache: deleting it costs the next read one walk, and nothing reads it as a record of a sync.
- **Open:** answers for repositories no longer configured stay in the file until it is deleted; they are a few bytes each.

## References

- [ADR 0008](0008-classify-drift-against-the-last-synced-content.md), the rule the history answers
- [ADR 0011](0011-the-cockpit-reads-off-the-terminal-loop.md), the reader this extends
- Explainers: [`docs/architecture/drift.md`](../drift.md), [`docs/architecture/tui-cockpit.md`](../tui-cockpit.md)
- Issue [#40](https://github.com/dsaenztagarro/dotsync/issues/40)
