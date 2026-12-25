# 0015. A run applies its rows, and nothing else writes

**Status:** Accepted · **Scope:** `src/plan.rs`, `src/run.rs`, `src/transfer.rs`, `src/mapping.rs` · **Decision:** every apply, whole or picked, goes through `plan::apply_rows`, and what the earlier versions did beside it is removed.

This records where the plain output and the files a run writes depart from the earlier versions on purpose, since both are otherwise a contract.

## Context

There were two ways to apply. A whole `--apply` walked each mapping's source again and copied everything in it, as the Ruby and Go versions did. The cockpit, and a run narrowed to a path, applied the rows the preview listed. [ADR 0007](0007-the-cockpit-applies-one-file-at-a-time-in-either-direction.md) left open which should win if they ever differed.

They differed. The whole run ignored by raw prefix where the preview does not, so it listed a file and never copied it. Each path had its own backup, and both named a mapping's folder by the last part of its path, so two mappings ending in `git` overwrote each other's copies.

A missing destination was an invalid mapping. Getting out of that state took a flag, which wrote during a preview, a question with four answers, and a section saying what was made. The copy already creates the folders it needs.

## Decision

```
config -> plan (rows) -> preview draws them
                      -> plan::apply_rows writes them: backup, transfer, state, hooks
```

- **One write path.** A whole run applies all of its rows: the removals first, then the writes in the order the configuration lists the mappings, so the later of two writing one file wins. Past them it only records: the files both sides already agreed on, and what each `only` mapping holds.
- **A backup holds the files and symlinks the rows overwrite or remove, each at its real path, a symlink as a symlink.** The folders above an entry are spelled without links as it is saved, so nothing is written through a link the backup holds. What a backup already holds is never written over, so each run takes a folder of its own, and a row that cannot be saved is not applied. None is made when there are none.
- **A missing destination is valid**, and its files are additions. A missing source stays invalid, so a missing folder never reads as a request to delete.
- **Two symlinks are compared by their targets.** The preview used to miss a link whose target moved, which the whole copy then rewrote unseen, and to list a dangling link on every run.
- **Plain output is coloured only by the `Logger`,** which knows whether colour is on.
- **A flag that does nothing is not accepted.**

`script/parity.sh` writes two of these out of the oracle's output, by their exact shape: the colour around variable names, and the backup announced for a pull that overwrites nothing.

## Alternatives considered

- **Fix each fault where it is.** A number added to a colliding backup name and a check for a preview before creating folders are both small, but keep two write paths to hold in agreement.
- **Keep the whole-mapping copy as the one path.** It cannot apply a picked file, which the cockpit needs.
- **Keep a missing mirror invalid on a push.** It would guard against pushing before the dotfiles repository is cloned, at the cost of the whole state this removes. The preview lists every file as an addition and the apply asks.
- **Restore with one copy onto `/`.** `cp` on macOS fails setting attributes on folders the person does not own, so the guide copies the part under the home folder.

## Consequences

- **Easier:** what a preview lists is what an apply writes, and the parity harness and the cockpit exercise the same code. About 450 lines of code go.
- **Easier:** a new machine's first pull asks once.
- **Harder:** `push --apply --yes` creates a mirror folder that is missing, so an unattended push on a machine with no clone writes a folder a later `git clone` refuses to use.
- **Harder:** a script passing a removed flag stops with a usage error.
- **Limit:** a file whose content is equal on both sides and whose mode differs is not a row, so it is never touched. A whole run used to correct the mode as a side effect when the mapping had another change.

## References

- Issue [#46](https://github.com/dsaenztagarro/dotsync/issues/46).
- [ADR 0007](0007-the-cockpit-applies-one-file-at-a-time-in-either-direction.md), whose open question this settles.
- Explainers: [drift](../drift.md), [the cockpit](../tui-cockpit.md).
