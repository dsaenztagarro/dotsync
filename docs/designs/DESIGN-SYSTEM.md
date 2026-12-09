# Design system

dotsync's interface is a terminal one, and it is bound to a design system built for terminals.

- **Shared system:** [`cli-ds`](https://github.com/dsaenztagarro/cli-ds), the layer every terminal client builds on: the palette, the glyphs, the widgets and their rules.
- **Its widgets as code:** [`cli-ui`](https://github.com/dsaenztagarro/cli-ui), the ratatui crate the cockpit is drawn with.
- **dotsync's design repository:** [`dotsync-ds`](https://github.com/dsaenztagarro/dotsync-ds), which holds the briefs, the pages Claude Design returns, and the palette additions for the change kinds and the mapping flags.

One file crosses into this repository, the generated token set, vendored by `make design`.
`AGENTS.md` states the rules a change to the interface follows, and [ADR 0006](../architecture/decisions/0006-port-to-rust-on-the-shared-terminal-widgets.md) records why.
