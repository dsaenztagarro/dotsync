# 0006. Port dotsync to Rust, on the terminal widgets every client shares

**Status:** Accepted; its glyph default superseded by [0019](0019-every-glyph-is-drawn-in-its-icon-font-form-unless-the-config-declares-another.md) · **Scope:** language, runtime, presentation layer, design binding · **Decision:** dotsync is a Rust binary whose cockpit is drawn with `cli-ui`, the ratatui widgets every terminal client in the family shares, and painted from the token set `dotsync-ds` generates.

This supersedes [ADR 0002](0002-rewrite-in-go-as-a-single-binary.md), which chose Go and named Rust the close runner-up.
The goals of 0002 stand: one self-contained binary, no runtime prerequisites, a full-screen surface beside a first-class non-interactive CLI.
What changed is the ground under the choice.

## Context

When 0002 was written dotsync was the only terminal client, and the decisive axes were a solo port from Ruby and release tooling.
Since then three things became true:

1. **The shared widgets are code, not a specification.** `cli-ds` is the design system every terminal client builds on, and `cli-ui` is its widgets as a ratatui crate: the chrome, the bordered panel and its focus, the footer hints, the search prompt, the empty and failed panel states, the blocking screen, the notification tile. It exists because a widget specification transcribed into two applications drifted. A Go cockpit can only transcribe it a third time, in Lip Gloss.
2. **The token contract has one consumer shape.** A design repository generates `dist/tokens.toml`; an application vendors it and generates its colour module from it, with a test that fails while the two disagree. That shape exists in Rust, where the generated module implements `cli_ui::Theme`. In Go it would be built again, with nothing to implement.
3. **The cockpit had to be rebuilt anyway.** Applying from the screen, a file's content diff, and the two-way drift view ([ADR 0007](0007-the-cockpit-applies-one-file-at-a-time-in-either-direction.md), [ADR 0008](0008-classify-drift-against-the-last-synced-content.md)) replace most of the read-only cockpit. The part of the Go code worth keeping was the engine, about 4,400 lines with its tests.

## Decision

Reimplement dotsync in **Rust**, in this repository, as one crate.

```
  dotsync-ds/dist/tokens.toml          cli-ui (ratatui widgets)
            |                                   |
            v  make design                      |  Theme: one method a role
  design/tokens.toml                            |
            |                                   |
            v  UPDATE_TOKENS=1 cargo test --test tokens
  src/ui/tokens.rs  (generated, committed)      |
            |                                   |
            v                                   v
        ui::Palette  ---- implements ---->  cli_ui::Theme
            |
            v
   cockpit views compose cli-ui widgets and dotsync's own components
```

- **TUI:** ratatui through `cli-ui`, pinned by revision. A view composes shared widgets and the components in `ui::INVENTORY`, and names no colour and no glyph of its own.
- **Tokens:** `make design` vendors the token set, stamped with the `dotsync-ds` revision; `tests/tokens.rs` generates `src/ui/tokens.rs` and fails while it disagrees. One precedence inside the cockpit: the tokens, then the person's `[colors]` and `[icons]`.
- **Glyphs:** the plain-character set is the default; `[ui] glyphs = "nerd"` opts into the design system's Nerd Fonts icons. Nothing detects a font.
- **The classic line renderer keeps its own fixed colours.** Its output is a contract scripts compare, so tokens never reach it.
- **CLI:** clap, with the same commands and flags, the deprecated no-ops included.
- **The Go implementation moves out.** Its sources and history are kept in the archived `dotsync-go` repository, as the Ruby gem's are in `dotsync-ruby`.
- **Parity:** the Go binary of v0.6.1 becomes the oracle. `script/parity.sh` compares the plain output and the files written, scenario by scenario.

## Alternatives considered

- **Stay on Go and bind the design system there.** The engine is verified and the release story is mature. Rejected because every shared widget would be a second implementation of `cli-ui`, kept true by review alone, which is the failure `cli-ui` was extracted to end.
- **Keep the Go engine and put a Rust cockpit beside it.** Two toolchains and a process boundary for a tool this small, and the engine is the part that ports mechanically.
- **Call `cli-ui` from Go through a C interface.** A terminal frame is not a value worth marshalling across one.

## Consequences

- **Enables** one look across the family by construction, and every later `cli-ui` improvement arriving as a revision bump.
- **Costs** a second port inside a year. The engine's tests were ported with it, and the parity harness holds the plain output and the filesystem effects to the Go binary.
- **Changes** how a build is fetched: `cli-ui` is a private git dependency over SSH, so CI needs a read-only deploy key for it.
- **Changes** the release path: GoReleaser is gone, and cross-compiled archives are an open follow-up. (Release binaries: [ADR 0014](0014-the-release-binary-is-built-and-gated-on-an-apple-silicon-mac.md).)
- **Three deliberate departures** from the Ruby and Go behaviour, each in [ADR 0009](0009-a-configuration-is-self-contained-and-strict.md): an XDG base directory the environment lacks takes its default, a mapping naming an unset variable is invalid, and an unknown configuration key is an error.

## References

- [ADR 0002](0002-rewrite-in-go-as-a-single-binary.md), superseded by this record.
- `cli-ui`, the shared widget crate, and `cli-ds`, the design system it belongs to.
- `dotsync-ds`, the design repository whose `dist/tokens.toml` crosses into this one.
- Explainer: [`docs/architecture/tui-cockpit.md`](../tui-cockpit.md).
