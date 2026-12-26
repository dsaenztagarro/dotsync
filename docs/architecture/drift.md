# Drift

*How dotsync works out where a machine and its mirror disagree, and which way each difference leans.* Complementary to [ADR 0008](decisions/0008-classify-drift-against-the-last-synced-content.md), which records why differences are classified against the last-synced content and never guessed, and [ADR 0013](decisions/0013-the-drift-read-lists-rows-before-the-history-answers-and-remembers-its-answers.md), which records why the rows only the history classifies are listed first and its answers remembered; this records how the read behaves, so the mental model can be rebuilt without reading all the code.

## The mental model

A run answers for one direction. Drift answers for both: every two-way mapping is compared as a push and as a pull, and each file that differs is given a **lean**, the direction it should travel, with the reason in words.

The lean comes from a third value neither side holds: **the content both sides last agreed on**. dotsync records it whenever it writes a file. With it, two different copies are told apart as changed here, changed there, or changed on both sides. Without it, the mirror's git history can still say that this machine's copy is an old one. When nothing knows, the row says so and waits for a person.

## How it works

```
  two-way mapping (machine side as source)
        |
        +-- diff as a push --> files only the machine has, files that differ
        +-- diff as a pull --> files only the mirror has
        |
        v
  for each file that differs:
        base recorded? --yes--> hash both sides against it --> pull | push | conflict
              |
              no --> waits on the mirror's history (read ends here; settle goes on)
                       the machine's copy is an earlier commit of the mirror's file? --> pull
                       |
                       no --> differs, with the newer side named as a hint
        |
        v
  rows sorted: conflicts first, then push, pull, unclassified
        +
  each git repository a mirror path lives in: branch, ahead, behind, uncommitted
```

**The record** is one JSON file under the state directory, keyed by the machine-side path: the SHA-256 both sides held, the mirror-side path and when. It is written when a row is applied, when a whole applied mapping leaves a file equal on both sides, and when `watch` copies a file. A preview never writes it, and a record that cannot be read is an empty one.

**The git fallback** hashes the machine's copy the way git does and asks the mirror's repository whether a commit ever held that blob at the mirror's path. It runs only for a differing file with no recorded base, and a repository answers all such files at once: one `git hash-object --stdin-paths` for the machine copies and one `git log --raw` limited to their paths, which lists every blob each path held. A walk of the history costs a fraction of a second in a mirror of a few thousand commits, so it is never repeated per file, and its answers are remembered: `history.json` beside the record keeps each answer by repository, `HEAD` and the machine copy's object id, and forgets a repository's answers when its `HEAD` moves. A read whose answers are all remembered runs no `git log`; `DOTSYNC_NO_CACHE` keeps nothing. Each repository a mapping lives in is likewise found once per read, by the nearest directory holding a `.git` and one `git rev-parse --show-toplevel` for it. History simplification looks at all the paths together, so a version committed only on a side branch whose change a merge discarded can count as held, where a walk for that path alone would have pruned the branch.

**A file only one side holds** leans toward the side that lacks it, unless a base is recorded for it: then it was synced and one side has since lost it, and the row is unclassified, since sending it back and deleting its twin are both defensible.

**The mirror's repository** is read through the git CLI and never changed. A mirror behind its upstream, with uncommitted files, or ahead of its upstream each become one caveat line. "Behind" is as of the last fetch unless a fetch was asked for.

**The read runs in two stages.** `drift::read` walks the sides and classifies every row the record can, listing the rows that wait on the history in `Drift::unsettled` with the reason *reading the mirror's history*; `drift::settle` answers them through `History` and sorts again. A piped or `--json` `status` does both before printing; the cockpit draws the first and lands the second when it arrives.

**The same read has three faces,** all of them `dotsync status`. At a terminal it opens the cockpit on it. In a pipe it prints one field-ordered line a file and one a repository. Under `--json` the rows, the repositories and the caveats are three keys of one document, beside the mappings and the configuration. It exits 0 whenever it could read; `--exit-code` asks it to answer 0 when the two sides agree, 3 when every difference leans, some to a push and some to a pull or all one way, and 4 when one needs a person ([ADR 0017](decisions/0017-status-is-the-one-read-and-every-answer-has-a-json-face.md)).

## Failure modes

- **The mirror is not a git repository, or git is not installed** → no repository lines and no fallback; differences with no recorded base are unclassified.
- **The state file is missing, unreadable or from before a file was copied by hand** → the affected rows read as unclassified or as a conflict. Neither is applied without a person choosing a direction.
- **One side of a mapping does not exist yet** → every file of the other side is a row, leaning toward the side that lacks it. Each direction is read when its own source exists. When the mirror itself is not there nothing can be compared, and `status` fails with the reason, exiting 1 with or without `--exit-code`.
- **A mapping is invalid whichever way it is read** (an unset variable, nested paths) → it is skipped here as everywhere; the Mappings view says why.
- **A mirror rooted at its repository** → git's own directory is never listed as drift.
- **The remote cannot be reached on a fetch** → the read carries on with what the last fetch knew.
- **`history.json` is missing, unreadable or cannot be written** → the history is walked as if nothing were remembered; the answers are the same.

## See also

- [ADR 0008](decisions/0008-classify-drift-against-the-last-synced-content.md) and [ADR 0013](decisions/0013-the-drift-read-lists-rows-before-the-history-answers-and-remembers-its-answers.md), the decisions behind this mechanism, and [ADR 0017](decisions/0017-status-is-the-one-read-and-every-answer-has-a-json-face.md), which makes `status` its one verb
- [The TUI cockpit](tui-cockpit.md), which draws the Drift view and applies its rows
- [Switching machines](../guides/switching-machines.md), the user-facing guide, and [driving dotsync from an agent](../guides/agents.md), which reads it as JSON
