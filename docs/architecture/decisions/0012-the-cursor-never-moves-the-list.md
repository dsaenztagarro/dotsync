# 0012. The cursor never moves the list

**Status:** Accepted · **Scope:** `src/cockpit/view.rs` (the split between the list and the detail panel) · **Decision:** the list's region is a function of the body and the visible rows only, never of the selected row; the detail panel takes what the list leaves and fits its content into it.

This replaces two rules of [ADR 0004](0004-resolve-the-layout-per-frame-from-content-and-viewport.md): that a beside panel is as wide as its own content, and that a stacked list gives way to a tall panel down to a floor.
The rest of ADR 0004 stands.

## Context

ADR 0004 resolves the layout from the content each frame, and the detail panel's content is the selected row's detail, which ends on that file's diff.
A diff's height and widest line change from one row to the next, so the split moved with the cursor:

```
cursor on a short diff                     cursor moves to a long diff
+- list ---------+                         +- list ---------+
| a b c d e f g  |                         | a .. e         |  <-- the list shrinks to its floor
+----------------+                         +----------------+
+- detail -------+                         +- detail ----------------+
| 2 lines        |                         | 40 lines                |
+----------------+                         +-------------------------+
```

Rows the person had ticked left the screen as they moved past a long diff and came back as they moved on; beside, the list's width, and where its paths were cut, changed on every row.
ADR 0004 accepted that filtering reflows the table.
The cursor is not that kind of state: it moves many times a second, and the list is what the person is reading while it does.

## Decision

The selection decides what the panels show, never where they are.

| Arrangement | List | Detail |
|---|---|---|
| Beside | the body's height; its width is the body less the panel's | two fifths of the body, less what the list needs whole; as tall as its rows |
| Below | as tall as its rows, up to half the body after the fixed rows, never fewer than five | what the list leaves; as tall as its rows inside that |

A diff longer than its region keeps showing whole hunks and counting the rest, and `enter` opens the full, scrollable detail.
The list reflows when its rows change, by filtering, a refresh or a switch of view, as ADR 0004 allows.

## Alternatives considered

- **Size the panel by the tallest detail of every visible row.** As stable, and it wastes no row on a run of short diffs, but each frame would read every row's diff instead of the selected one's, which [ADR 0011](0011-the-cockpit-reads-off-the-terminal-loop.md) keeps off the loop.
- **A floating diff toggled per row.** It covers the rows being ticked and costs an open and a close per file, where the docked panel follows the cursor with no key; `d` already hides the panel and `enter` already shows one file's whole diff.
- **Scroll the diff inside the panel.** Useful, but it adds a focus to the panel and keys to move it, and `enter` already gives a scrollable view. It does not stop the list from moving, so it is not a substitute for this rule.

## Consequences

- **Easy:** moving through the list. Every row stays where it was, so ticks can be read at a glance as the cursor passes.
- **Harder:** a long list with only short diffs below it leaves blank rows under the panel that ADR 0004 gave to the list. Closing the panel with `d` gives them back.
- **Obligation:** nothing measured from the selected row may feed the list's region. A test that moves the cursor onto a long diff and checks the list's border holds this.

## References

- [ADR 0004](0004-resolve-the-layout-per-frame-from-content-and-viewport.md): the per-frame layout this amends
- Explainer: [`docs/architecture/tui-cockpit.md`](../tui-cockpit.md)
