# 0019. The views are three, and the footer is a row of ribbons

**Status:** Accepted · **Scope:** the cockpit's frame (`src/cockpit/app.rs`, `src/cockpit/view.rs`, `src/cockpit/watch.rs`), the shared widget crate's footer and tab row · **Decision:** every command opens the same three views, `differences`, `mappings` and `config`; the footer and the tab row are the shared crate's ribbons; and a pending `g` is shown with the keys that complete it.

This amends [ADR 0018](0018-the-views-are-a-tab-row-moved-through-with-gt-and-gT.md).
What stands from it: the views are a row under the header, `gt` and `gT` move through them, and the row shortens and never leaves.

## Context

`status` named its first view `drift` and a push or a pull named its own `changes`.
Each command has only one of the two, both answer what differs, and the two names made one place on the screen look like two.

The shared design system then replaced its tab row and its footer with one shape, the ribbon, and every other client took it with a set of conventions: the key list first, the way to other places named once as `g`, and a pressed prefix shown while it waits.
Under ADR 0018 a pressed `g` left no trace, so a person who paused could not tell whether it had been taken, and every footer spent a hint on `gt` alone.

## Decision

- **Three views, the same three for every command.** The first is `differences`: which way each file leans on `status`, what the run would do on `push` and `pull`. The rows, their marks and the keys that act on them stay those of the command. `mappings` and `config` follow.
- **The footer is the shared crate's ribbons.** Each hint is one ribbon with its key and its label. A row too narrow drops whole hints, lowest rank first, and shortens none. `?` comes first and never leaves; `q` leaves first.
- **`g` is one hint, `go to`.** While it waits, its ribbon leads the footer as the selected one, followed by what completes it: `t` the next view, `T` the previous one, `g` the first row or the top, and `esc` to cancel. At the floor the prefix loses its word before the next view loses its place.
- **The header drops whole steps.** A trail too long for its row gives up the command before the path, and never cuts a letter; the counts shorten first.
- **The selected view is told apart by its fill and by weight.** The shared ribbon draws no selection bar, and dotsync adds none.

## Alternatives considered

- **Keep `drift` and `changes` as the names.** They are precise, and the read and the run do differ. The panel's title and the header's counts already say which is on screen, so the view's name repeated it at the cost of a second name for one place.
- **Fold both reads into one list.** A lean and a change are different facts, and a run is one direction; one list would have to drop one of them.
- **Keep dotsync's own footer of equal slots.** It kept every key in place as the row narrowed, and it would be the one client whose footer reads differently.
- **Add a selection bar to the ribbon here.** A mark on a shared shape belongs in the shared system, where every client gets it.

## Consequences

- **Easy:** a person who knows another client of the design system knows this frame, and the footer says what a prefix is waiting for.
- **Easy:** the views read the same whatever command opened them.
- **Harder:** a narrow footer names fewer keys, since a hint leaves whole where it used to shorten. The key list holds them all.
- **Harder:** with no colour, weight alone marks the selected view, and a terminal that draws no bold shows none. This reopens if the shared ribbon gains a mark of its own.
- **New obligation:** a key that completes a prefix is added to the prefix's footer with it.
- **New obligation:** the composition check of [ADR 0010](0010-check-each-views-composition-against-its-page-state.md) reads the views' names and order and the footer's keys from the ribbons. It no longer reads which view is selected, which plain text cannot show.

## References

- Issue [#51](https://github.com/dsaenztagarro/dotsync/issues/51), under the epic [#50](https://github.com/dsaenztagarro/dotsync/issues/50)
- [ADR 0006](0006-port-to-rust-on-the-shared-terminal-widgets.md), why a shape every client needs lives in the shared widget crate
- Explainer: [`docs/architecture/tui-cockpit.md`](../tui-cockpit.md), how the cockpit works today
