# 0008. Classify drift against the last-synced content

**Status:** Accepted · **Scope:** `src/drift.rs`, `src/state.rs`, `src/repo.rs`, the `status` cockpit and the `drift` verb · **Decision:** dotsync reads every two-way mapping in both directions and says which way each difference leans, from a record of the content both sides last agreed on, with the mirror's git history as the fallback and no guess when neither knows.

## Context

A push preview and a pull preview each answer for one direction.
After working on another machine the question is neither: it is which side is ahead, file by file.
Answered wrong it loses work quietly: a pull installs a stale file over an edit, or a push buries what the other machine pushed.

Two more things go wrong before dotsync runs at all.
The mirror is a git repository, and a mirror that was never pulled makes every later answer stale.
And a mirror with uncommitted or unpushed changes means the other machines never get them.

## Decision

```
  machine file L        mirror file R        base B: the content dotsync
                                             last made both sides hold
  L != R
    |
    +-- B known --+-- hash(L) == B  -> pull      (changed in the mirror)
    |             +-- hash(R) == B  -> push      (changed on this machine)
    |             `-- neither       -> conflict  (changed on both sides)
    |
    `-- B unknown +-- L equals an earlier commit of R  -> pull
                  `-- otherwise                        -> differs (unclassified,
                                                          the newer side named)
  only L exists   -> push, unless B is known: it was synced and the mirror lost it
  only R exists   -> pull, unless B is known: it was synced and this machine lost it
```

- **The base is recorded when dotsync writes.** Every applied file, and every file a whole applied mapping leaves equal on both sides, has its SHA-256 recorded under `$XDG_STATE_HOME/dotsync/synced.json`, keyed by the machine-side path. A preview never writes it.
- **The record is a hint.** Unreadable or absent, it is empty, and differences read as unclassified. Nothing is refused over it.
- **The mirror's git history stands in for a missing base.** A machine copy whose blob the repository once committed at the mirror's path is behind it. That classifies a new machine's first read without any record.
- **Nothing is guessed.** A difference neither source classifies is `differs`. Modification times are shown as a hint and never decide a direction.
- **The mirror's repository is read, never changed.** Its branch, how far it is from its upstream and its uncommitted files become one caveat line each. `--fetch`, or `f` in the cockpit, asks the remote first; without it "behind" is as of the last fetch.
- **`status` opens on the Drift view** at a terminal, and `dotsync drift` is its headless twin: one field-ordered line a file, `--json`, and an exit code that answers the question (0 agree, 3 every difference leans, 4 one needs a person).
- **Applying follows the lean.** `a` sends each row the way it leans and leaves a conflict or an unclassified row alone until the person says `p` or `l`.

## Alternatives considered

- **Compare modification times.** A checkout, a restore or a touch moves them without changing content, and a wrong guess overwrites work.
- **Record the base on every read, so the first `status` already has one.** A read that writes is a surprise, and the git fallback covers the first read where it matters.
- **Run `git pull` on the mirror for the person.** dotsync syncs files between two trees; moving a repository's history is a different act with its own failure modes, so it is named in a caveat with the command.

## Consequences

- **Easy:** opening `dotsync status` after switching machines and seeing, in one screen, what to pull, what to push and what needs a decision.
- **Harder:** the state file is per machine and can be stale after files are copied by hand; a stale base reads as a conflict, which is the safe way to be wrong.
- **Open:** one-way `[push]` and `[pull]` mappings have no drift view, since only one of their ends is theirs to write.
- **Open:** a file deleted on one side after a sync is shown as unclassified, and nothing offers to delete its twin. It reopens when someone needs deletions to travel without `force`.

## References

- [ADR 0007](0007-the-cockpit-applies-one-file-at-a-time-in-either-direction.md), which lets a drift row be applied.
- Explainer: [`docs/architecture/drift.md`](../drift.md).
