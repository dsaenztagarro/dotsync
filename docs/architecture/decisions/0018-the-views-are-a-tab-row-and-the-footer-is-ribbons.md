# 0018. The views are a tab row, moved through with `gt` and `gT`

**Status:** Accepted; its view names, its selection mark and its footer amended by [ADR 0019](0019-the-views-are-three-and-the-footer-is-ribbons.md) · **Scope:** the cockpit's frame and key grammar (`src/cockpit/app.rs`, `src/cockpit/view.rs`), the shared widget crate's screen frame · **Decision:** the cockpit names its views in a row of their own under the header, drawn by the shared widget, with the selected view marked by shape and by colour; `gt` and `gT` move between views, and no other key does.

This records where the views are named and which keys move between them.
Both were settled before, in the panel's title and on `tab` and the number keys, and both of those answers used something the shared design system had given another meaning.

## Context

The views were listed in the main panel's title as its meta, in secondary text, the selected one in capitals.
That slot is the shared design system's place for what narrows one panel, a filter or an outcome, and it is the first part a narrow title drops: at the floor the screen named no view at all.
Capitals were the only mark of the selected view, in the same muted ink as the others.

`tab` and `shift+tab` moved between views, and so did the number keys.
The shared key grammar gives `tab` to the next field, and it has no number key for a view, so an application that follows it elsewhere contradicted it here.
Neither the design system nor the widget crate had a tab component, so every client would have drawn its own.

## Decision

```
+----------------------------------------------------------+
| brand  >  command                              counts    |   header
| > drift 4   mappings 27   config                         |   the tab row
| + 4 files . /filter -----------------------------------+ |   body: the panel's title is
| |  rows                                                | |   its count and its filter
| +------------------------------------------------------+ |
|  keys                                                    |   footer
+----------------------------------------------------------+
```

- **A row of their own.** The views are named on one row between the header and the body, on every screen of the cockpit that has views. A screen with none, the watch and the setup screen, has no such row and its body keeps it.
- **Drawn by the shared widget.** The row is a part of the shared screen frame, which the cockpit hands its views, the count of each and which one is shown. dotsync draws no tab of its own and names no colour or glyph for one.
- **Marked by shape and by colour.** The selected view carries the selection bar a selected row carries everywhere, and the selection's fill. On a terminal with no colour the bar alone tells it apart.
- **A count where the view has a natural one.** The views that list rows show how many they hold before any filter; the view of settings shows none. While a read is in flight or has failed no view shows a count, as the panel's count slot shows none.
- **The row shortens, it never leaves.** Too wide for the terminal, it first loses every count and then draws each idle view as its initial. The selected view's name is never cut. The views are worded so that the shortest form fits the forty-column floor.
- **The row costs the body one row.** The heights under which the detail panel is not drawn, and under which the caveats and the column header give way, are measured on the body, so the tab row is paid for in one place.
- **`gt` and `gT`.** `g` waits for the key it prefixes: `gt` is the next view and `gT` the previous one, each wrapping at its end, and `gg` is the first row, or the top of the full view. Wherever the row is drawn and the keyboard is not held by the filter, the confirmation or the key list, the two keys move it: from a file's full view they leave it for the next or previous view. `g` followed by any other key does nothing, and that key is not acted on; a pending `g` is not shown and does not expire. `tab`, `shift+tab` and the number keys no longer move between views.
- **Every view's footer names `gt`.** The hint is added once to whatever a view lists, ranked with the filter and after it, so on a footer too narrow for every hint the filter gives way first and stays in the key list.
- **The panel's title is its count and its filter.** It names no view.

## Alternatives considered

- **Tabs in the header row.** The design system puts hierarchy there, the command and what it is looking at, and views are peers; the command's name would have to leave the header to make room.
- **Tabs in the panel's title.** What was built: navigation attached to one panel, in the slot for that panel's filters, and dropped first when the title is narrow.
- **Number keys, kept beside `gt`.** They are not in the shared key grammar, and a second way to do one thing is a second thing to advertise.

## Consequences

- **Easy:** the views read as tabs at a glance, at every width down to the floor and without colour; another terminal client gets the same row from the same widget.
- **Easy:** `tab` is free for the next field, should a view ever grow one.
- **Harder:** moving between views is two keystrokes where it was one, and `g` alone no longer jumps to the first row.
- **New obligation:** a key that starts with `g` goes through the one pending-`g` state both the list and the full view read; neither grows a `g` binding of its own.
- **New obligation:** the composition check of [ADR 0010](0010-check-each-views-composition-against-its-page-state.md) reads the tab row into each view's outline, the views in order and which one is selected, so a page and a frame that disagree on it fail.
- **Harder:** the widest footer holds seven hints where it held six, so it shortens its labels sooner.
- **Open:** the full view's footer does not name `gt`, though the keys act there; this reopens if people look for them.

## References

- Issue [#51](https://github.com/dsaenztagarro/dotsync/issues/51), under the epic [#50](https://github.com/dsaenztagarro/dotsync/issues/50)
- [ADR 0003](0003-interactive-tui-as-an-additive-tty-only-layer.md), whose one screen of tabs this draws and moves through differently
- [ADR 0004](0004-resolve-the-layout-per-frame-from-content-and-viewport.md) and [ADR 0012](0012-the-cursor-never-moves-the-list.md), which govern the body the row sits above
- [ADR 0006](0006-port-to-rust-on-the-shared-terminal-widgets.md), why a shape every client needs lives in the shared widget crate
- Explainer: [`docs/architecture/tui-cockpit.md`](../tui-cockpit.md), how the cockpit works today
