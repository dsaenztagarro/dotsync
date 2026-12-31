# 0020. A long list is one window, and its border counts the rows out of sight

**Status:** Accepted · **Scope:** the cockpit's lists and its full view (`src/cockpit/app.rs`, `src/cockpit/view.rs`), the shared widget crate's window · **Decision:** a list longer than its panel is one continuous run of rows seen through a window the app keeps between frames; the panel's top border counts the rows out of sight above and below, and no row is spent saying where the cursor is; a page is the rows in view; and a ctrl chord is its own key, never the letter it is held with.

This records how rows that do not fit are shown and moved through, in the lists and in the full view.
It supersedes the overflow rule of [ADR 0004](0004-resolve-the-layout-per-frame-from-content-and-viewport.md), under which a list longer than its window ended in a `row N of M` line.

## Context

Each view drew its rows through a list whose state was rebuilt every frame.
A window rebuilt each frame has forgotten where it was, so it can only place the cursor at an edge: moving down pinned the cursor to the last row and slid every row past it, and moving back up slid them all again.
[ADR 0012](0012-the-cursor-never-moves-the-list.md) stopped the cursor from moving the list's region; inside the region the rows still moved on every key.

```
window rebuilt each frame                  window kept between frames
k, k from row 10 of 20, five in sight      k, k from row 10 of 20, five in sight

  r6       r5       r4                       r6       r6       r6
  r7       r6       r5                       r7       r7       r7
  r8       r7       r6                       r8       r8     > r8
  r9       r8       r7                       r9     > r9       r9
> r10    > r9     > r8                     > r10      r10      r10
```

Three more things followed from the same missing state.

- **A row said where the cursor was.** A long list gave its last row to `row N of M`, and the full view wrote ` line 1-20 of 80 ` on its bottom border: two forms for one fact, and one of them cost a row of the list.
- **A page was fifteen rows.** `pgdn` moved fifteen whatever the panel held, so it skipped rows on a short panel and fell short of a screenful on a tall one.
- **A ctrl chord acted as its letter.** Keys were matched by their character alone, so `ctrl+d` closed the detail panel and `ctrl+f` fetched the mirror's remote, which is the opposite of what either chord means in every pager.

The shared widget crate now ships the window every terminal client uses, `cli_ui::Scroll`, with the distances a key moves it, `cli_ui::Move`, and the shared design system the two marks its counts are drawn with.

## Decision

**One window a view, kept by the app.**
The app holds a window for each view beside that view's cursor, and one for the full view while it is open.
The frame that draws the rows stands the window: it tells it how many rows there are and how many it has room for, and draws only the rows the window returns.
The window moves only as far as keeps the cursor two rows from each of its edges while rows remain that way, less in a panel too short to spare them, and it never shows a blank row that a row could fill.
Moving inside it moves the cursor and nothing else.

**The top border counts what is out of sight.**

```
+ 30 changes ------------------- ^ 12 . 8 v +
|   [ ] + file12                             |
| > [ ] + file13                             |
```

The counts ride at the far end of the panel's top border, in secondary text, drawn by the shared window from the `scroll-up` and `scroll-down` glyph decisions.
A side with nothing out of sight is left out, and a list that fits says nothing.
The full view counts its lines the same way, in the same place.
No row of the panel is spent on the position, and the full view's bottom border is plain.

**A page is the rows in view.**

| Key | Moves |
|---|---|
| `j` / `k`, arrows | one row |
| `ctrl+d` / `ctrl+u` | half the rows in view |
| `ctrl+f` / `ctrl+b`, `pgdn` / `pgup` | the rows in view |
| `g g` / `G`, `home` / `end` | to the first / the last row |

In a list these move the cursor and the window follows; in the full view, which has no cursor, they move the window.
The rows in view are those the last frame drew, so the same key moves a screenful at any size.

**A ctrl chord is its own key.**
The motions above are matched first, chords before plain keys.
Any other chord does nothing: it never reaches the letter's meaning, it types nothing into the filter, and it does not complete or start the `g` prefix.
`ctrl+c` quits, as before.
Plain `d` still opens and closes the detail panel and plain `f` still fetches.

**[ADR 0012](0012-the-cursor-never-moves-the-list.md) stands.**
The window is fed the number of rows, the room the panel has for them and the cursor's index.
None of those is measured from what the selected row holds, so the list's region is still a function of the body and the visible rows only.

## Alternatives considered

- **Keep ratatui's own list state between frames.** It would stop the slide, but it has no margin, so the cursor reads the list's last row with nothing below it, and each client would keep its own page arithmetic. The shared window is one rule for every client and is what the shared system specifies.
- **Keep the cursor centred.** The window is then always known, with no state, but every key moves every row, which is the motion this decision removes.
- **Numbered pages.** A page as a place suits a source that answers in pages. Every read here is whole and in memory, and a page boundary would split neighbours that are compared by eye.
- **Keep `row N of M`, on the border.** It says where the cursor is, which the cursor already shows, and not how much lies each way. The counts answer what a person scrolling asks: is there more, and how far.
- **A scrollbar.** It costs a column of every row for less than the two counts say, and the shared system does not draw one.
- **Let `ctrl+d` keep closing the panel.** Nobody chose it; it fell out of matching by character. A chord that silently fetches a remote is the more expensive surprise.

## Consequences

- **Easy:** reading a long list. Rows stay where they are while the cursor moves among them, ticks included, and a page key moves exactly a screenful.
- **Easy:** the list has one more row, the one the position took.
- **Harder:** the position is no longer written as a number. The first count plus the cursor's place in the window gives it; the full view's title still reads `N of M` for which row is open.
- **New obligation:** the page grids vendored under `design/frames/` are drawn by the design project and still end the mappings list on `row N of M`. The composition check of [ADR 0010](0010-check-each-views-composition-against-its-page-state.md) names that entry as superseded by this record until the page is redrawn, and its outline leaves out what the far end of a top border counts, since how many rows a run has was never composition. When the page is redrawn the named entry goes.
- **New obligation:** the key list names every motion; the footer is unchanged, since its ribbons are already ranked to the width and the key list is where a page key is looked up.
- **Left open:** the key list and the detail panel still count what they cut and do not scroll. The key list closes on any key, and the panel has no focus ([ADR 0012](0012-the-cursor-never-moves-the-list.md), *Scroll the diff inside the panel*).

## References

- Issue [#61](https://github.com/dsaenztagarro/dotsync/issues/61)
- `cli-ui`'s `Scroll` and `Move` (`src/scroll.rs`), and its README
- [ADR 0004](0004-resolve-the-layout-per-frame-from-content-and-viewport.md), whose overflow rule this supersedes
- [ADR 0010](0010-check-each-views-composition-against-its-page-state.md), the composition check and how it reads a page that lags
- [ADR 0012](0012-the-cursor-never-moves-the-list.md), the rule the window keeps
- [ADR 0018](0018-the-views-are-a-tab-row-and-the-footer-is-ribbons.md), the `g` prefix and the footer's ranks
- Explainer: [`docs/architecture/tui-cockpit.md`](../tui-cockpit.md), how the cockpit works today
