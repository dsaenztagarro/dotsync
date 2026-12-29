# AGENTS.md

Instructions for AI agents working on this codebase. This is the single source of truth agents read before doing anything; keep it current.

## Model selection & task tracking

Every task you plan or pick up carries an explicit **complexity** rating and the **model** it runs on — state both (`complexity · model · why`) in the plan, the epic ticket, or the task list so the choice is deliberate and reviewable, not implicit. When you decompose work, tag each piece; don't leave the model a running default nobody chose.

- **Default to the most capable model.** Correctness-critical, interdependent, or context-heavy work — the path-matching/diff engine, the config deep-merge, the write path, anything where a subtle mistake changes which files a run moves — stays there even when it is large. Delegating hard work to a cheaper run because it's tedious is a false economy.
- **Escalate to a cheaper/faster model only when the complexity genuinely pays off there** and the task isn't the correctness-critical / interdependent / context-heavy kind above. When it's a close call, stay on the capable model.
- **Record the call, one clause of why.** e.g. `complexity: complex · model: <capable> · why: parity-critical glob semantics`. The rating is about consequence and coupling, not line count.

## Improving this workflow (raise the hand)

This project runs on the [agent-sdlc](https://github.com/dsaenztagarro/agent-sdlc) template. A reusable, project-agnostic improvement to the workflow itself goes upstream through `/sdlc:template-feedback`, as one checklist item on the template's open feedback issue; a project-specific rule stays here.

## Project Overview

`dotsync` is a single, self-contained **Rust** binary that synchronizes dotfiles between a machine and a mirror repository, in either direction, with a full-screen cockpit that shows each file's content diff and applies any file alone, a two-way drift read, backups, filtering, hooks, and a live-watch daemon. See the [README](README.md).

It is the third implementation of one tool: a Ruby gem (now [`dsaenztagarro/dotsync-ruby`](https://github.com/dsaenztagarro/dotsync-ruby)), a Go binary up to v0.6.1 (archived at [`dsaenztagarro/dotsync-go`](https://github.com/dsaenztagarro/dotsync-go)), and this one. **The plain line output and what a run writes are a contract with those earlier versions**: a change to either is checked against an older binary with the parity harness. Where this version departs on purpose, a decision record says so; the verbs and flags themselves are this version's own ([ADR 0016](docs/architecture/decisions/0016-no-command-is-status-and-the-surface-names-nothing-twice.md)). The rationale and alternatives are in the ADRs under `docs/architecture/decisions/`.

## Tech Stack

- **Language:** Rust (edition 2024). No runtime prerequisites in the shipped binary beyond `git`, which the drift read uses when the mirror is a repository and does without when it is not.
- **CLI:** clap: the command tree, the flag surface, and the exit-code contract.
- **TUI:** ratatui, through [`cli-ui`](https://github.com/dsaenztagarro/cli-ui), the widgets every terminal client of the design system shares. A private git dependency pinned by revision ([ADR 0006](docs/architecture/decisions/0006-port-to-rust-on-the-shared-terminal-widgets.md)).
- **Config:** `toml`, parsed to a dynamic table for the deep-merge, then read into mappings.
- **Content diff:** `similar`. **Filesystem watch:** `notify`. **Sync state:** `sha2` and `serde_json`.

## Neighbouring repositories

The repositories this one depends on directly, and no others.

| Repository | Checkout | What it is for |
|---|---|---|
| `cli-ui` | `~/Code/cli-ui` | the widget crate the cockpit draws with; the build fetches its pinned revision, the checkout is for reading or changing a widget |
| `cli-ds` | `~/Code/cli-ds` | the shared design system, where each of those widgets is specified before it is built |
| `dotsync-ds` | `~/Code/dotsync-ds` | dotsync's own design repository, the checkout `make design` vendors from |

## Common Commands

```bash
# gate:    make gate                     # the ship gate, what CI runs
# targets: make help                     # every other target; the Makefile is what each does
# test:    cargo test                    # a single check by hand; no make alias for it
# run:     cargo run -- <command> [flags]
```

## Architecture

dotsync is layered so that **the engine computes data and renders nothing**, the single most important rule. Each consumer (the plain line renderer, the cockpit, the headless verbs and the tests) draws the same values. This keeps the cockpit additive and the non-interactive contract intact.

```
              +-----------+     +--------+     +--------+     +-----------------+
  config ---> |  mapping  | --> | engine | --> |  plan  | --> | run (lines)     | --> stdout
  (TOML)      |           |     | (Diff) |     | drift  |     | cockpit (TUI)   | --> terminal
              +-----------+     +--------+     +--------+     | cli verbs       |
                                                  |           +-----------------+
                                                  v
                                   transfer, backups, hooks, sync state
```

Key modules under `src/`:

- `paths`: `$VAR` and `~` expansion against an `Env` (process, then `[vars]`, then XDG defaults), lexical cleaning, the macOS `/tmp` translation.
- `fnmatch`, `fsutil`: Ruby-compatible glob matching with default flags, size-first comparison, the walk.
- `mapping`: one source synced to one destination, with its `force`, `only`, `ignore`, hooks and validity.
- `engine`: the diff of one mapping: source index, subtree pruning, force-mode removals, ignore filtering.
- `backup`: what a pull keeps of the files it replaces, one folder a run.
- `transfer`: one file's atomic copy, symlink recreation, type-conflict refusal, empty-folder pruning.
- `config`: TOML load, `source`, `include`, deep-merge, `[vars]`, shorthands, validation, the self-reference finding.
- `plan`: every mapping's changes computed once; applying its rows, all of them or any, which is the one write path; orphans.
- `drift`, `state`, `repo`: the two-way read, the last-synced record, the mirror as a git repository.
- `textdiff`: one file's content difference as lines.
- `run`, `render`, `watch`: the plain line face and the watch daemon.
- `outcome`: the labelled block a verb leaves on a terminal when it stops or finishes with no list to show.
- `ui`: the generated token module, the palette, and dotsync's own components (`ui::INVENTORY`).
- `cockpit`: the session and snapshot, the app's pure state, the views, the terminal loop, and the watch screen.
- `cli`: clap, the TTY gate that picks the renderer, the headless verbs and their exit codes.

**Parity harness:** `script/parity.sh` runs an older dotsync and this checkout against the same fixtures and diffs the output and the trees each leaves.

## Documentation Conventions

- **Architecture Decision Records** live in `docs/architecture/decisions/` — one decision per file, numbered, **immutable once accepted** (a changed decision is a new ADR that supersedes the old). Follow [`docs/architecture/decisions/template.md`](docs/architecture/decisions/template.md); the [README](docs/architecture/decisions/README.md) states the conventions. Record a decision that's architecturally meaningful (a data-model or interface contract, a cross-cutting integration choice, a parity/compatibility boundary) as an ADR — not local code choices.
- **How-to guides**, one task per file, live in `docs/guides/`, for users and for maintainers, and the folder's README lists them all; **how-it-works explainers** in `docs/architecture/*.md`. Keep them distinct: an ADR is *why we chose X*, an explainer is *how it works today*, a guide is *how you do X*.
- **Markdown prose is one line per paragraph** (or semantic line breaks), never fixed-column hard wraps.

## Preserve Architectural Understanding

For any non-trivial mechanism — the diff engine's pruning/source-index scheme, the config deep-merge, the drift read, the cockpit's loop — keep a *how-it-works* explainer under `docs/architecture/` (a plain `*.md`). This is **complementary to ADRs, not a substitute**: the ADR records *why*; the explainer records *how it actually works today* so a maintainer (or a future agent) can rebuild the mental model without reverse-engineering the code.

- **When you build or materially change such a mechanism, write or update its explainer as part of the same work** — don't wait to be asked, and cross-link the explainer and its ADR both ways. Use [`docs/architecture/EXPLAINER-TEMPLATE.md`](docs/architecture/EXPLAINER-TEMPLATE.md).

## Documentation Style

When creating diagrams in documentation or code comments:
- Use simple ASCII characters (`+`, `-`, `|`, `v`, `^`, `>`) instead of Unicode box-drawing characters.
- This ensures consistent rendering across all fonts, terminals, and editors.

```
Good (ASCII):
+--------+     +--------+
| Box A  |---->| Box B  |
+--------+     +--------+
```

## Design

Design lives in [`dotsync-ds`](https://github.com/dsaenztagarro/dotsync-ds): the palette additions, the briefs, the pages Claude Design returns, and the generator. It extends [`cli-ds`](https://github.com/dsaenztagarro/cli-ds), the design system every terminal client shares, and its widgets arrive here as code, through `cli-ui`. This repository is code and decision records only.

Two things cross the boundary, and both are data: the token set, and the page grids the composition tests read ([ADR 0010](docs/architecture/decisions/0010-check-each-views-composition-against-its-page-state.md)).

```
dotsync-ds/dist/tokens.toml  ->  design/tokens.toml  ->  UPDATE_TOKENS=1 cargo test --test tokens  ->  src/ui/tokens.rs
```

- `design/frames/*.txt` are four page states as rows and columns of text, vendored by the same `make design`. A test reduces each cockpit view and its grid to an outline of regions, nesting and row order and fails when they differ.
- `design/tokens.toml` is vendored by `make design`, stamped with the revision it came from. `src/ui/tokens.rs` is generated, and `cargo test --test tokens` fails while it is hand-edited or stale.
- **Every glyph is drawn in its icon-font form** unless `[ui] glyphs` declares `unicode` or `ascii`, and in ASCII under a locale that is not UTF-8; the rule is `cli-ui`'s `glyph_form`, and dotsync keeps no copy. Output that is not a terminal never takes the icon-font form ([ADR 0019](docs/architecture/decisions/0019-every-glyph-is-drawn-in-its-icon-font-form-unless-the-config-declares-another.md)).
- **No colour or glyph outside the token set**, the person's `[colors]` and `[icons]`, and the plain renderer's fixed defaults. A missing token is a brief to `dotsync-ds`, never a local literal.
- **A view composes only from a closed inventory**: `cli-ui`'s widgets and the components in `ui::INVENTORY`. A widget every terminal client needs goes to `cli-ds` through its briefs.
- **Every read the cockpit shows is also a verb** with a stable, field-ordered plain line and `--json`, colour gated on a terminal and on `NO_COLOR`, and an exit code that answers a question about the domain.
- **A read that failed never renders as empty**, and a first run is a setup screen, never a stack trace.
- **The cockpit never opens** for a pipe, `CI`, `TERM=dumb`, `--no-tui`, `--quiet`, `--yes` or `--apply`.
- A page shows the surface; what the code does is decided here, by a test or a decision record. **Code cites a decision record or a test, never a brief or a design page.**

### The names the design skills read

- **Design repository:** `dotsync-ds`
- **Design checkout:** `~/Code/dotsync-ds`
- **Regenerate command:** `rake tokens`
- **Design suite:** `rake`
- **Artefact form:** `token set`
- **Artefact source:** `dist/tokens.toml`
- **Artefact vendored at:** `design/tokens.toml`
- **Vendor command:** `make design`
- **Triage command:** none: the code reads token names only through the generated module, so a name the set no longer defines fails `cargo build`
- **Own component styles:** none: the components in `src/ui/` paint only through the generated token module
- **Shared design system:** `cli-ds`
- **Shared system channel:** vendored into `dotsync-ds` and resolved into the artefact; the widgets arrive through the `cli-ui` revision in `Cargo.toml`
- **Decision records:** `docs/architecture/decisions/`

## Testing Guidelines

### Test the real thing; don't mock the object under test

A test that stubs the very thing it is checking proves the stub, not the app. Default to **real collaborators and fixtures**: build actual `Mapping`s over real temp directories, run the real diff/transfer, and assert on real filesystem outcomes. The tests beside each module run against real temporary trees, and `tests/cli.rs` runs the built binary — extend that style. A test's name states the rule it holds, so `cargo test -- --list` reads as what the tool does.

Reserve test doubles for **genuine boundaries**, never the object under test or its in-process collaborators:
- **The network / external services.**
- **Infrastructure you cannot stand up in a unit test.**
- **Forced-error injection you cannot otherwise reproduce** (e.g. permission/disk-full errors).

The tell for an over-coupled test: refactoring an implementation, without changing behavior, breaks the test. Rewrite it against real objects and observable outcomes.

### Verify the runtime surface

When a change has a runtime surface, **drive it and observe the behavior** before considering it done — passing tests are necessary, not sufficient. The cockpit is driven in a real terminal session. For a change to the plain output or to what a run writes, the parity harness against an older dotsync is the authoritative check.

## CI / gate

Before a change ships, `make gate` must be green (also what the `sdlc` plugin's build and review steps defer to).
It is the single definition of the gate: its checks are the `gate` target in the [`Makefile`](Makefile), and CI runs that target.
CI runs on Linux only; macOS is gated when a release is published ([releasing guide](docs/guides/releasing.md), [ADR 0014](docs/architecture/decisions/0014-the-release-binary-is-built-and-gated-on-an-apple-silicon-mac.md)).

For a change to the plain output or to what a run writes, additionally: `make parity` passes against an older dotsync.
It is not part of `make gate` because it needs an oracle binary, which CI does not have.
How a build and CI read the private `cli-ui` — the pin, the key, the `CLI_UI_DEPLOY_KEY` secret, granting and rotating access — is described once, in [cli-ui's README](https://github.com/dsaenztagarro/cli-ui#depending-on-it-from-another-repository).

## Development Workflow

For any new feature or significant change:

1. **Create a GitHub issue** documenting the change (summary, acceptance criteria, technical notes).
2. **Create a feature branch** named after the issue: `git checkout -b <issue>-<slug>`.
3. **Implement & test** — write tests alongside the change; run the gate frequently; drive the runtime surface.
4. **Record decisions** — architecturally meaningful decision → an ADR; new/changed mechanism → its explainer.
5. **Open a PR** with `gh pr create`, body ending `Closes #<issue>`; merge with `gh pr merge --squash` once the gate is green.

For larger, multi-ticket work, plan it with the `sdlc` plugin's **`/sdlc:plan`** and build it with **`/sdlc:build-batch`**; the plugins are installed once per machine from the agent-sdlc marketplace, never copied into this repository.
