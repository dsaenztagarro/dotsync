# The TUI cockpit

*How the interactive screen behind `dotsync` and the preview commands actually works today.* Complementary to [ADR 0006](decisions/0006-port-to-rust-on-the-shared-terminal-widgets.md), which records why it is drawn with the shared widgets and painted from generated tokens, [ADR 0007](decisions/0007-the-cockpit-applies-one-file-at-a-time-in-either-direction.md), which records why it applies and where it never opens, [ADR 0011](decisions/0011-the-cockpit-reads-off-the-terminal-loop.md), which records why it reads off the terminal loop, [ADR 0004](decisions/0004-resolve-the-layout-per-frame-from-content-and-viewport.md), which records why the layout is resolved per frame, and [ADR 0018](decisions/0018-the-views-are-a-tab-row-and-the-footer-is-ribbons.md), which records why the views are three, named in a tab row moved through with `g t` and `g T`, and why the footer is ribbons; this records how it behaves, so the mental model can be rebuilt without reading all the code.

## The mental model

The cockpit is **a pure function of the latest snapshot**. The session computes a snapshot, the mappings and either the run's changes or the two-way drift, from the same values the plain renderer prints. The app holds that snapshot and its own presentation state. A key that would write returns an effect; the loop that owns the terminal carries it out through the session and asks for a fresh snapshot. Every read, a snapshot or the content difference of the row under the cursor, runs on a reader thread the loop owns and comes back as a value the loop hands to the app. Nothing in the app or the views touches the filesystem.

The second idea: **the cockpit is one of two faces.** The plain line renderer and the cockpit read the same data, and exactly one runs per invocation, decided before any output. Every read the cockpit shows also exists as a verb.

The third: **a view composes, it does not draw.** The frame and its tab row, the bordered panel and its focus, the footer hints, the filter, the empty state, the blocking screen, the caveat line and the notification tile are the shared widget crate's. The change mark, the flag gutter, the path cell, the change count, the scope label, the lean word, the tick and the diff line are dotsync's own, in a closed inventory. No view names a colour or a glyph: the palette resolves every decision of the generated token set at the depth the terminal draws.

## How it works

```
  cli: a preview at a usable terminal?
        |                         \
       yes                         no --> run::Run --> plain lines
        v
  Session { config, command, direction, palette }
        |  pending(): the configuration's facts, nothing read
        v
  App (state)  <---- key ----  terminal loop  ---- draw ---->  view::render
        |                        |      ^
        |  Effect::Apply /       |      |  Done::Read (Snapshot) / Done::Diff
        |  Refresh               v      |
        +----------------->  reader thread: session.snapshot(), textdiff::file_diff
                 session.apply -> plan::apply_rows -> transfer, backup, hooks, sync state
```

**The frame** is the design system's: one header row, the tab row, a body of bordered panels, one footer row. The header names the command, the configuration file when it fits, and counts that stand on every view, each spelled with its word and separated by a middle dot: the changes by kind, or how many rows lean each way, and the invalid mappings. A header row too short to spell them shows the same counts as marks, and a trail that still does not fit drops whole steps, the command before the path, never letters. A notification replaces the footer's hints while it lives; one that says what was left alone drops that part whole where the row is too narrow, and a refusal never drops its next step.

**The reads.** The screen opens on a list that says *loading*, before the first snapshot exists. Its spinner moves one frame every 100 ms: the loop sets the app's `tick` from the time elapsed, so drawing stays a function of the app's state. The loop asks the reader for a snapshot and keeps answering keys; while one is in flight only `q` and the keys that close an overlay act, so nothing is applied against rows about to be replaced. The loop numbers its reads and lands only the newest. When the cursor rests on a file, the loop asks for its content difference and waits up to 40 ms before drawing; a difference that takes longer shows its `diff` label with the word *loading* until it arrives. A difference is read once per snapshot, and one read against an earlier snapshot is dropped. A drift snapshot lands as soon as both sides are walked; its rows that wait on the mirror's history say so, and once nothing else is asked the reader settles them and the app takes the settled drift with the cursor kept on its file ([ADR 0013](decisions/0013-the-drift-read-lists-rows-before-the-history-answers-and-remembers-its-answers.md)). A newer read drops a settle not yet landed.

**The views** are named in the tab row under the header, which the shared frame draws from the views the cockpit hands it ([ADR 0018](decisions/0018-the-views-are-a-tab-row-and-the-footer-is-ribbons.md)). `status`, which a run with no command is ([ADR 0016](decisions/0016-no-command-is-status-and-the-surface-names-nothing-twice.md)), `push` and `pull` have the same three: `differences`, `mappings` and `config`. The first holds the drift rows on `status` and the run's changes on the other two; in the code they are two tabs, `Tab::Drift` and `Tab::Changes`, which share a name. Each view is a ribbon; the selected one has the accent fill and bold text, and with no colour bold alone. A view that lists rows shows how many it holds before any filter, and none while a read is in flight or has failed. A row too wide loses every count, then draws each idle view as its initial; the selected name is never cut. The panel's title is the count of its rows and what they are, and a kept filter rides in it with matched against total; it names no view.

**The `g` prefix.** `g` moves nothing: the app remembers it for one key. `g t` is the next view and `g T` the previous one, wrapping, from the list and from the full view, which they leave; `g g` is the first row in the list and the top in the full view. While it waits the footer leads with the `g` ribbon and names what completes it, and `esc` cancels. As the row narrows the completions leave whole before the word `go to` does, and `esc` stays. Any other key after `g` is dropped with it. The list and the full view read the same remembered `g`, in one place ahead of either's own keys. Every view's footer names the prefix once, as `g go to`.

**The detail panel** follows the cursor with the row's path, its kind or its lean and what that lean means, the mapping it belongs to and, for a file, the unified diff of what would change, each behind a label in secondary text. Where it goes depends on the body and the visible rows, never on the selected row, so moving the cursor never moves the list ([ADR 0012](decisions/0012-the-cursor-never-moves-the-list.md)). It sits beside the list when the list, drawn whole, leaves 44 columns spare: there it takes two fifths of the terminal, less what the list needs, and is as tall as its rows, while the list keeps the body's height. Otherwise it goes below: the list is as tall as its rows up to half the body, never fewer than five, and the panel is as tall as its rows in what is left. A diff too long for the panel shows the whole hunks that fit and counts the rest, never stopping inside a hunk unless the first alone is too tall. `d` closes it. It is not drawn where the body has fewer than ten rows, where `enter` replaces the body with the same detail and the two files the row stands for, scrollable. In that full view `j/k` and `pgup`/`pgdn` scroll, `g t` and `g T` leave it for the next or previous view, `J/K` open the next or previous row, and `space` ticks the row and opens the next, as it ticks and moves on in the list; its title shows whether the row is ticked.

**The watch** is a second screen over the same frame. `watch::Listening` owns the watchers and reports each thing it saw or did as a value; the plain stream prints a line for each and the screen records them in a log, newest first, folding a file copied again right after itself into one counted row. The screen never decides what is copied: it polls the keyboard, asks the listener for the next report with a short patience, and redraws.

**The overlays** are the confirmation and the key list, each centred on the body. The confirmation counts the files going each way and those a lean leaves alone; the key list names the view's own keys first and then what its marks mean. While either is up, or a filter is being typed, the footer names only the keys that leave it.

**Applying** is `space` to tick, `a` for the ticked rows or the one under the cursor, `A` for all. On a run `r` sends a row against the run's direction; on `status` `p` and `l` send it as a push or a pull, and `a` sends each row the way it leans. Every apply opens a confirmation that states how many files go which way, and only `y` proceeds. A clean apply returns to the list with one notice; one where a write or a hook failed replaces the body with the result, each failed write with its cause and each hook with what it printed, until any key.

**The layout** is solved each frame from the content and the width. The heights that decide what is drawn, the detail panel's ten rows and the eight under which the caveats and the mappings table's column header give way, are the body's, so the tab row is counted once, by the frame. In the mappings table a field gives way whole, in a fixed order, before a path is cut: the change counts, then the destination, then the flag gutter. A path is cut in its middle, keeping more of its tail. The footer is ribbons, one a hint: hints leave whole by rank, `q` and motion first, and the key list, which comes first, never leaves.

**Colour and glyphs.** The depth is decided once: a terminal, `NO_COLOR` unset, then `COLORTERM` before `TERM`. A terminal that claims neither truecolor nor 256 colours gets none, never the sixteen ANSI slots. The glyph form is decided once by the shared widget crate's rule, `cli_ui::glyph_form`, from `[ui] glyphs` and the locale: the icon-font form with nothing declared, the declared form otherwise, and ASCII under a locale that is not UTF-8; dotsync passes the declaration and the locale in and keeps the icon-font form off output that is not a terminal ([ADR 0019](decisions/0019-every-glyph-is-drawn-in-its-icon-font-form-unless-the-config-declares-another.md)). The form draws the change and flag marks, a tick's two states, the footer's enter and space caps, and every mark a shared widget draws, which reads them through `Theme::glyphs`; the key list spells those two keys, so it says what each cap means. The person's `[colors]` and `[icons]` apply on top of the tokens, and nowhere else.

## Failure modes

- **Not a terminal, `CI`, `TERM=dumb`, `--no-tui`, `--quiet`, `--yes` or `--apply`** → the plain renderer runs; the cockpit is never constructed.
- **The configuration cannot be loaded** → a blocking screen says what is wrong, the files read on the way, and that nothing was changed; on leaving it the same words go to standard error and the exit is 1.
- **A row fails to apply** → the others still apply; the tile names the file and the cause, in the failed-read colour, and the next snapshot still lists the row.
- **A hook fails** → the files were written; the tile says which hook and its error output.
- **The terminal is narrower than the floor or a few rows tall** → nothing reflows further and the frame is clipped; no size panics.
- **A read fails** (a folder that became unreadable, say) → the panel says so with the cause and `R retry`, its title's count slot reading *count unknown*; it is never drawn as an empty list. While a read is in flight the slot reads *loading*. When the first read fails and the person leaves before any read lands, its cause goes to standard error and the exit is 1, as before the screen opened.
- **The reader thread stops** → the panel fails with that cause; it never shows the last rows as current.
- **A file changes while the cockpit is open** → the snapshot is as of the last read; `R` reads again, and every apply ends in a fresh read.

## See also

- [ADR 0006](decisions/0006-port-to-rust-on-the-shared-terminal-widgets.md), [ADR 0007](decisions/0007-the-cockpit-applies-one-file-at-a-time-in-either-direction.md), [ADR 0011](decisions/0011-the-cockpit-reads-off-the-terminal-loop.md), [ADR 0004](decisions/0004-resolve-the-layout-per-frame-from-content-and-viewport.md), [ADR 0012](decisions/0012-the-cursor-never-moves-the-list.md), [ADR 0005](decisions/0005-show-mappings-by-scope-not-by-repeated-root.md) and [ADR 0018](decisions/0018-the-views-are-a-tab-row-and-the-footer-is-ribbons.md), the decisions behind this mechanism
- [Drift](drift.md), what the differences view reads on `status`
- [Using the cockpit](../guides/cockpit.md), the user-facing guide
