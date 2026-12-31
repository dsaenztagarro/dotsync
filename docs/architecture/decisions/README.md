# Architecture Decision Records

This folder holds **Architecture Decision Records (ADRs)** — short documents that capture one significant technical decision each: what we decided, *why*, the alternatives we rejected, and the consequences.

We keep ADRs because the reasoning behind a non-obvious call is institutional memory that a closed pull request or issue throws away.
An ADR answers the question a future maintainer actually asks — *"why is it built this way?"* — without anyone having to remember.

## Conventions

- **One decision per file.** Filename is `NNNN-kebab-case-title.md`, zero-padded (`0002-...`).
  Numbers are allocated in order and never reused.
- **Header line.** Every ADR opens with a bold `**Status:** ... · **Scope:** ... · **Decision:** ...` line.
- **Status lifecycle:** `Proposed` → `Accepted` → (`Superseded by NNNN` | `Deprecated`).
- **Accepted ADRs are immutable.** Don't rewrite the reasoning after acceptance — if the decision changes, write a new ADR and mark the old one `Superseded by NNNN`.
  Fixing typos or adding a forward-link is fine.
- **Diagrams are ASCII** (`+ - | v ^ >`), per the repo documentation conventions.

ADRs record **decisions and their rationale.** They do not replace **how-to guides** (`docs/guides/`) or **architecture overviews** (`docs/architecture/*.md`), which explain how the system works today rather than *why* a particular fork was chosen.

## Adding an ADR

1. Copy [`template.md`](template.md) to `NNNN-your-title.md` (next free number).
2. Fill in Context / Decision / Alternatives considered / Consequences.
3. Add a row to the index below.
4. If the decision is tracked by an issue or shipped in a PR, link it from the ADR.

## Index

| ADR | Title | Status |
|-----|-------|--------|
| [0001](0001-record-decisions-as-adrs.md) | Record architecture decisions as ADRs | Accepted |
| [0002](0002-rewrite-in-go-as-a-single-binary.md) | Rewrite dotsync in Go as a single binary | Superseded by 0006 |
| [0003](0003-interactive-tui-as-an-additive-tty-only-layer.md) | The interactive TUI is an additive, TTY-only, read-only layer | Superseded by 0007; how its tabs are named and moved through superseded by 0018 |
| [0004](0004-resolve-the-layout-per-frame-from-content-and-viewport.md) | Resolve the cockpit's layout per frame from content and viewport | Accepted; its panel sizing superseded by 0012, its overflow rule by 0020 |
| [0005](0005-show-mappings-by-scope-not-by-repeated-root.md) | Show mappings by scope, not by repeated root | Accepted |
| [0006](0006-port-to-rust-on-the-shared-terminal-widgets.md) | Port dotsync to Rust, on the terminal widgets every client shares | Accepted; its glyph default superseded by 0019 |
| [0007](0007-the-cockpit-applies-one-file-at-a-time-in-either-direction.md) | The cockpit applies, one file at a time, in either direction | Accepted |
| [0008](0008-classify-drift-against-the-last-synced-content.md) | Classify drift against the last-synced content | Accepted |
| [0009](0009-a-configuration-is-self-contained-and-strict.md) | A configuration is self-contained and strict | Accepted |
| [0010](0010-check-each-views-composition-against-its-page-state.md) | Check each view's composition against its page state | Accepted |
| [0011](0011-the-cockpit-reads-off-the-terminal-loop.md) | The cockpit reads off the terminal loop | Accepted |
| [0012](0012-the-cursor-never-moves-the-list.md) | The cursor never moves the list | Accepted |
| [0013](0013-the-drift-read-lists-rows-before-the-history-answers-and-remembers-its-answers.md) | The drift read lists rows before the history answers, and remembers its answers | Accepted |
| [0014](0014-the-release-binary-is-built-and-gated-on-an-apple-silicon-mac.md) | The release binary is built and gated on an Apple Silicon Mac | Accepted |
| [0015](0015-a-run-applies-its-rows-and-nothing-else-writes.md) | A run applies its rows, and nothing else writes | Accepted |
| [0016](0016-no-command-is-status-and-the-surface-names-nothing-twice.md) | No command is `status`, and the surface names nothing twice | Accepted |
| [0018](0018-the-views-are-a-tab-row-and-the-footer-is-ribbons.md) | The views are a tab row moved through with `g t` and `g T`, and the footer is ribbons | Accepted |
| [0019](0019-every-glyph-is-drawn-in-its-icon-font-form-unless-the-config-declares-another.md) | Every glyph is drawn in its icon-font form unless the configuration declares another | Accepted |
| [0020](0020-a-long-list-is-one-window-and-its-border-counts-the-rows-out-of-sight.md) | A long list is one window, and its border counts the rows out of sight | Accepted |
