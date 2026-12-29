# 0018. The views are a tab row moved through with `g t` and `g T`, and the footer is ribbons

**Status:** Accepted · **Scope:** the cockpit's frame and key grammar (`src/cockpit/app.rs`, `src/cockpit/view.rs`, `src/cockpit/watch.rs`), the shared widget crate's tab row and footer · **Decision:** every command opens the same three views, named in a row of ribbons under the header; `g t` and `g T` are the only keys between them; the footer on every screen is a row of ribbons in which a pending `g` leads with the keys that complete it; and the shared widget crate draws both rows.

This records where the views are named, which keys move between them, and what the footer is.
Each was settled before with something the shared design system gives another meaning: the views in the slot of a panel's filters, `tab` and the number keys for moving, and a footer of dotsync's own.

## Context

The views were muted words in the main panel's title, the selected one in capitals.
That slot is the shared design system's place for what narrows one panel, a filter or an outcome, and it is the first part a narrow title drops: at the floor the screen named no view at all.
`status` named its first view `drift` and a push or a pull named it `changes`; each command has only one of the two, both answer what differs, and the two names made one place on the screen look like two.

`tab` and `shift+tab` moved between views, and so did the number keys.
The shared key grammar gives `tab` to the next field and has no number key for a view.

The footer was a row of equal slots that shortened together.
The shared design system draws the footer as ribbons, names the way to other places once as `g`, and shows a pressed prefix while it waits; a pressed `g` here left no trace.

The pattern both rows follow is the shared design system's: its ViewTabs and FooterHints specs, which draw the tab row as Zellij draws its tab bar and the footer as Zellij draws its status bar.

## Decision

```
+----------------------------------------------------------+
| brand  >  command                              counts    |   header
| [ view 1 ][ view 2 ][ view 3 ]                           |   the tab row
| + count . /filter -------------------------------------+ |   body: the panel's title is
| |  rows                                                | |   its count and its filter
| +------------------------------------------------------+ |
| [ <?> help ][ <key> label ] ... [ <g> go to ]            |   footer
+----------------------------------------------------------+
```

- **Three views, the same for every command:** `differences`, `mappings`, `config`. The first holds which way each file leans on `status` and what the run would do on `push` and `pull`; its rows, marks and keys stay the command's own.
- **A row of their own.** The views are named on one row between the header and the body, on every screen that has views, the full view of a file included. A screen with none, the watch and the setup screen, has no such row.
- **Drawn by the shared widget.** The tab row and the footer are the shared crate's ribbons. dotsync hands it the views, their counts and which one is shown, or the hints and their ranks, and draws no tab or footer of its own. Every colour and glyph of a ribbon comes from the generated token module.
- **The selected view is told apart by its fill, and without colour by weight.** The shared ribbon draws no selection bar, and dotsync adds none.
- **A count where the view has a natural one.** A view that lists rows shows how many it holds before any filter; none while a read is in flight or has failed.
- **The tab row shortens, it never leaves.** Too wide, it loses every count, then draws each idle view as its initial; the selected name is never cut. Its height is paid once, by the body, so the heights under which the detail panel and the caveats give way are the body's.
- **`g t` and `g T`.** `g` waits for the key it prefixes: `t` the next view and `T` the previous one, each wrapping; `g` the first row, or the top of the full view, which `t` and `T` leave. Any other key after `g` does nothing and is dropped with it. `tab`, `shift+tab` and the number keys move nothing between views.
- **The footer is ribbons, one per hint.** `? help` comes first and never leaves; a row too narrow drops whole hints by rank, `q` first, and shortens none. `g go to` is one hint on every view.
- **A pending `g` leads the footer** as the selected ribbon, followed by what completes it and `esc` to cancel. As the row narrows the completions leave whole, the first row's jump first, then the previous view, then the next view; the word `go to` leaves only once none is left, and `esc` never leaves.
- **The panel's title is its count and its filter.** It names no view.
- **The header drops whole steps** when its trail is too long, never letters.

## Alternatives considered

- **Tabs in the header row:** the header holds hierarchy, the command and what it looks at, and views are peers.
- **Tabs in the panel's title:** navigation attached to one panel, in the slot for its filters, and the first thing a narrow title drops.
- **`drift` and `changes` as the first view's names:** the panel's title and the header's counts already say which is on screen, so a second name for one place bought nothing.
- **Number keys beside `g t`:** not in the shared key grammar, and a second way to do one thing.
- **A footer of equal slots:** it kept every key as the row narrowed, but dotsync would be the one client whose footer reads differently.
- **A selection bar on the selected ribbon, added here:** a mark on a shared shape belongs in the shared system, where every client gets it.

## Consequences

- **Easy:** a person who knows another client of the design system knows this frame, and the footer says what a prefix is waiting for.
- **Easy:** `tab` is free for the next field, should a view grow one.
- **Harder:** moving between views is two keystrokes, and `g` alone moves nothing.
- **Harder:** a narrow footer names fewer keys, since a hint leaves whole; the key list holds them all.
- **New obligation:** a key that starts with `g` goes through the one pending-`g` state the list and the full view both read, and a key that completes it is added to the pending footer with it.
- **New obligation:** the composition check of [ADR 0010](0010-check-each-views-composition-against-its-page-state.md) reads the views' names and order and the footer's keys from the ribbons, so a page and a frame that disagree on them fail. It does not read which view is selected, which plain text cannot show.
- **Open:** with no colour, weight alone marks the selected view, and a terminal that draws no bold shows none. This reopens if the shared ribbon gains a mark of its own.

## References

- Issue [#51](https://github.com/dsaenztagarro/dotsync/issues/51), under the epic [#50](https://github.com/dsaenztagarro/dotsync/issues/50)
- The shared design system's [ViewTabs](https://github.com/dsaenztagarro/cli-ds/blob/master/system/components/ViewTabs/README.md) and [FooterHints](https://github.com/dsaenztagarro/cli-ds/blob/master/system/components/FooterHints/README.md) specs
- Zellij's [tab bar](https://github.com/zellij-org/zellij/tree/main/default-plugins/bars/src/tab_bar) and [status bar](https://github.com/zellij-org/zellij/tree/main/default-plugins/bars/src/status_bar), which those specs follow
- [ADR 0003](0003-interactive-tui-as-an-additive-tty-only-layer.md), whose tabs this names and moves through differently
- [ADR 0004](0004-resolve-the-layout-per-frame-from-content-and-viewport.md) and [ADR 0012](0012-the-cursor-never-moves-the-list.md), which govern the body the tab row sits above
- [ADR 0006](0006-port-to-rust-on-the-shared-terminal-widgets.md), why a shape every client needs lives in the shared widget crate
- Explainer: [`docs/architecture/tui-cockpit.md`](../tui-cockpit.md), how the cockpit works today
