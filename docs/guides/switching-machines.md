# Switching machines

After working on another machine, a push or a pull preview shows what differs but not which side is ahead.
`dotsync` answers that file by file, on a terminal and in a script.

## 1. Update the mirror first

When the mirror is a git repository, a line above the rows says what to do to it before syncing:

- **behind its upstream**: `git pull` in the mirror first, or a `dotsync pull` installs stale files. Pass `--fetch`, or press `f`, to compare against the remote as of now.
- **uncommitted files** or **ahead of its upstream**: commit and push the mirror, or the other machines never see what you pushed with dotsync.

## 2. Read which way each file leans

| A row says | Because | What `a` does |
| --- | --- | --- |
| `push` | it changed on this machine since dotsync last synced it, or only this machine has it | sends it to the mirror |
| `pull` | it changed in the mirror since the last sync, only the mirror has it, or this machine's copy equals an earlier commit of the mirror's | brings it onto this machine |
| `conflict` | it changed on both sides since the last sync | nothing: read the diff, then `p` or `l` |
| `differs` | the copies differ and nothing says which side moved | nothing: read the diff, then `p` or `l` |

dotsync knows which side moved because it records each file's content when it syncs it, under `$XDG_STATE_HOME/dotsync/`.
On a machine with no record yet, it asks the mirror's git history instead, and remembers the answers in `history.json` in the same folder until the mirror's `HEAD` moves; `DOTSYNC_NO_CACHE` turns that memory off.

## 3. Sync

In the cockpit, `A` sends every row the way it leans, then settle each `conflict` and `differs` row with `p` or `l`.
See [using the cockpit](cockpit.md).

## In a script

```sh
dotsync status           # <lean> <held-by> <machine path> <mirror path> <reason>
dotsync status --json
dotsync status --fetch --exit-code && echo "nothing to sync"
```

With `--exit-code`, `status` exits `0` when the sides agree, `3` when they differ and each file leans to a push or to a pull, `4` when at least one needs a person to pick a direction, and `1` when it could not compare them. Without it, `status` exits `0` whenever it could read.

How the read works: [the drift explainer](../architecture/drift.md) and [ADR 0008](../architecture/decisions/0008-classify-drift-against-the-last-synced-content.md).
