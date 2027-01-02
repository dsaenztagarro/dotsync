# Changelog

All notable changes to this project are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

Versioning continues the line of the original Ruby gem (now [`dotsync-ruby`](https://github.com/dsaenztagarro/dotsync-ruby), last released at 0.4.6): this binary reads the same configuration and reproduces the same behavior, so it is a continuation of the same tool rather than a new one.

## [Unreleased]

### Added

- **The full view after `enter` ticks the file and steps to the next.** `space` ticks the file and opens the next one, as it does in the list, and `J/K` step between files; the title shows whether the file is ticked and its place in the list, and the footer and the key list name both keys. Paging stays on `pgup`/`pgdn`.

- **Every release carries a prebuilt Apple Silicon binary.** `dotsync-aarch64-apple-darwin.tar.gz` and its `.sha256` are attached to the release, under names that carry no version, so `releases/latest/download/` always serves the newest; the README's Installation section downloads and checks it. `make release`, on an Apple Silicon Mac with the tag checked out, runs the gate, builds the binary and publishes it; CI gates on Linux only ([ADR 0014](docs/architecture/decisions/0014-the-release-binary-is-built-and-gated-on-an-apple-silicon-mac.md)).

### Changed

- **Breaking: a list longer than its panel scrolls as one window, and its top border counts the rows out of sight.** The rows stay where they are while the cursor moves among them, and move only to keep two rows in view beyond it; before, the cursor stuck to the last row and every key slid the whole list. The panel's top border reads `↑ 12 · 48 ↓`, a side with nothing hidden left out, in place of the `row N of M` line that took the list's last row, and the full view counts its lines the same way in place of `line 1–20 of 80`. A page is the rows in view, not fifteen: `pgdn` and `pgup`, now also `ctrl+f` and `ctrl+b`, with `ctrl+d` and `ctrl+u` for half of it, and `home` and `end` in the full view too. A ctrl chord no longer acts as its letter: `ctrl+d` closed the detail panel and `ctrl+f` fetched the mirror's remote ([ADR 0020](docs/architecture/decisions/0020-a-long-list-is-one-window-and-its-border-counts-the-rows-out-of-sight.md)).

- **Breaking: the cockpit draws every glyph in its Nerd Fonts form unless `[ui] glyphs` declares another.** With nothing declared it drew plain characters, so the tab row's and the footer's ribbons ended in `[` and `]` where the design draws arrows. Now a UTF-8 terminal draws the icon-font form of every mark, the ribbons' ends, the ticks, the key caps, the spinner and the change and flag marks; `[ui] glyphs = "unicode"` or `"ascii"` is the one opt-out, a word other than `nerd`, `unicode` or `ascii` is a configuration error naming the three, and a terminal whose locale is not UTF-8 draws plain characters whatever is declared. Output that is not a terminal never carries the icon-font form: piped lines draw plain characters even under `glyphs = "nerd"` ([ADR 0019](docs/architecture/decisions/0019-every-glyph-is-drawn-in-its-icon-font-form-unless-the-config-declares-another.md)).

- **Breaking: the cockpit's views are a tab row, moved through with `g t` and `g T`.** The views were muted words in the main panel's title, the selected one in capitals, and a narrow title dropped them first; `status` named the first `drift`, and `push` and `pull` named it `changes`. Every command now has the same three, `differences`, `mappings` and `config`, on a row of their own under the header, each with its count; too wide, the row drops its counts and then shortens the other views to their initials. `g t` is the next view and `g T` the previous one, wrapping, from the list and from a file's full view, and `g g` jumps to the first row where `g` alone did. `tab`, `shift+tab` and the number keys no longer move between views, and the panel's title is its count and its filter ([ADR 0018](docs/architecture/decisions/0018-the-views-are-a-tab-row-and-the-footer-is-ribbons.md)).

- **The footer is a row of ribbons, as in the other clients of the design system.** `? help` comes first and never leaves; a narrow row drops whole hints by rank instead of shortening every label. `g go to` names the prefix once, and once `g` is pressed the footer shows it waiting, with the keys that complete it and `esc` to cancel. A header too narrow for its trail drops whole steps instead of cutting letters.

- **Breaking: `dotsync` with no command runs `status`.** It printed usage. It takes `status`'s flags, opens the cockpit at a terminal and prints `status`'s plain lines into a pipe. A flag ahead of a verb is refused as a usage error, so `dotsync --fetch pull` is written `dotsync pull --fetch` ([ADR 0016](docs/architecture/decisions/0016-no-command-is-status-and-the-surface-names-nothing-twice.md)).

- **`drift` and `watch` report a configuration they cannot load as the other verbs do:** the labelled block at a terminal, the plain line elsewhere. They printed the plain line everywhere.

- **A tick and the footer's enter and space caps follow the glyph set.** They are drawn from the design system's check and key decisions: an unticked row reads `[-]` in plain characters and a ticked one `[x]`, with a checkbox mark in the Unicode and Nerd Fonts sets, and the footer shows enter as `>`, `↵` or its icon and space as `_`, `⎵` or its icon.

- **The loading spinner turns, and every mark follows the glyph set.** A read in flight showed one still braille frame whatever the terminal could draw; it now steps through the set's own frames. The marks on notifications, a failed read, the configuration error screen and a cut text follow the set too, so the plain set draws no Unicode mark there. A warning notification fills the footer row, and a notification too long for it drops its last part whole instead of cutting it.

- **`dotsync status` lists the drift before the mirror's history answers.** The rows that only the history can classify, files both sides hold with no record of a sync, say they are reading it and take their lean when it arrives; the cursor stays on its file. The answers are remembered in `history.json` under the state directory for the mirror commit they were asked at, so a second read at the same commit runs no history walk. `DOTSYNC_NO_CACHE` now turns that memory off ([ADR 0013](docs/architecture/decisions/0013-the-drift-read-lists-rows-before-the-history-answers-and-remembers-its-answers.md)).

- **Moving the cursor never moves the list.** The detail panel's size no longer follows the selected file's diff: below the list, the list keeps its rows up to half the terminal and the panel takes the rest; beside it, the panel keeps one width. A long diff still shows whole hunks and counts the rest ([ADR 0012](docs/architecture/decisions/0012-the-cursor-never-moves-the-list.md)).

### Removed

- **Breaking: the `diff` verb, the `init` alias, and the flags `--dry-run`, `--legend`, `--show-mappings`, `--show-env`, `--show-options`, `--only-config` and `--only-mappings`.** Each is a usage error. `push` previews unless it is given `--apply`, so it replaces `diff` and `--dry-run`; `setup` replaces `init`; `-v` prints every section, and `mappings` prints the mappings alone ([ADR 0016](docs/architecture/decisions/0016-no-command-is-status-and-the-surface-names-nothing-twice.md)).

- **Breaking: `status` and `watch` take only the flags they read.** `status` takes `--config`, `--verbose`, `--fetch` and `--no-tui`, and no paths; `watch` takes `--config`, `--quiet`, `--verbose` and `--no-tui`. They accepted `--apply`, `--yes` and the others and ignored them.

- **Breaking: the flags `--create-dest`, `--only-diff`, `--trace`, `--no-legend`, `--no-config`, `--no-mappings`, `--no-diff-legend` and `--no-diff`.** Passing one is an error. `--create-dest` is no longer needed, and the others did nothing ([#46](https://github.com/dsaenztagarro/dotsync/issues/46)).

- **The question asked for each missing destination folder.** An apply creates what it needs, after the one confirmation.

### Fixed

- **A tick is its check mark alone.** In the Nerd Fonts and Unicode forms the mark is already a box, and every row drew it inside brackets, a box within a box. It is now drawn alone, in the list and in the full view's title, and a row's path takes the two cells. Plain characters keep `[x]` and `[-]`, where the brackets are the box.

- **A ribbon's two arrows match.** In the tab row and the footer the arrow a ribbon opens with was a different size from the one it closes with, and its edges were soft: a terminal draws the closing arrow itself, to the exact pixels of the cell, and took the opening one from the font. Both ends are now that one arrow, and the opening one is drawn cut out of the ribbon's fill, as Zellij draws its ribbons. The Unicode and ASCII forms are unchanged.

- **A backup holds each file at its real path,** the folders above it spelled without links. Two mappings whose paths ended in the same name shared one folder, and the second overwrote the first. A backup now holds only the files and symlinks the pull overwrites or removes, a symlink as a symlink, and a pull that only adds files makes none. Nothing is written through a link the backup holds, and each pull has a folder of its own. A file that cannot be saved is left as it was and reported ([ADR 0015](docs/architecture/decisions/0015-a-run-applies-its-rows-and-nothing-else-writes.md)).

- **A missing destination is new files, not an invalid mapping.** The preview lists them and the apply creates the folder, and `status` and `drift` list a folder only one side has. A push creates it only inside a git repository, so it never takes the place of a mirror not cloned yet, and `drift` fails with the reason rather than reporting that the sides agree. A file on one side and a folder on the other is still invalid.

- **An apply writes exactly what its preview lists.** A whole run skipped a file whose name began with an ignored one, `cachet` beside an ignored `cache`, after listing it; and stopped a mapping at its first failure. A file that meets a folder of its name is now listed too, and refused with its cause.

- **A pull no longer removes a file another mapping still selects.** Two `only` mappings of one shorthand, one in a shared base and one in a machine's file, each took the other's files for orphans.

- **`watch` honours `only`.** It copied every file that changed under a mapping's folder to the mirror.

- **`ignore` means the same everywhere, and takes globs as documented.** `*.key` matched nothing. `cache` also covered `cachet` in a whole run, in `watch`, and in what `force` leaves alone; now it covers `cache` and what is under it, so `force` can remove a `cachet` the source lacks.

- **A symlink is compared by its target.** One whose target moved is listed as a change, and one that leads nowhere is no longer listed as added on every run.

- **Plain output holds no colour in a pipe or under `NO_COLOR`.** The variable names in the mappings and invalid paths were always coloured.

## [0.7.0] - 2026-12-16

### Added

- **Each cockpit view is checked against the page that draws it.** A test reduces the view and its page state to an outline of regions, nesting and row order at the page's own size, and fails when they differ ([ADR 0010](docs/architecture/decisions/0010-check-each-views-composition-against-its-page-state.md)).

- **A long diff in the detail panel shows whole hunks.** As many hunks as fit are drawn, then one line counts the rest, `+3 hunks · enter`; when not even the first fits, it is cut and the last line says how many lines lie below. A key list or confirmation too tall for the terminal ends on a line counting what it could not show.

- **The detail panel takes only the room it needs.** It sits beside the list when the list leaves 44 columns spare, as wide as its own rows and at most two fifths of the terminal, and as tall as its rows; otherwise it goes below, both panels hugging their rows and the list keeping five. Under twelve rows it is not drawn, and under ten the caveats and the column header give way. A list longer than its panel ends on a line saying where the cursor is. A key list line too long for a narrow terminal ends on an ellipsis, and a mapping's detail wraps like every other.

- **An apply that did not go cleanly holds the screen.** When a write or a hook fails, the cockpit lists every write that failed with its cause and the advice for it, then every hook that ran with what a failed one printed, under one line saying how many of the files asked for were written. Any key returns to the list. It was one notice naming the first failure only.

- **`dotsync watch` is a screen on an interactive terminal.** What it copied and when, newest first, with a removal saying the mirror's copy was kept and an error staying in view; beside it, the mappings it listens to and how many it could not watch. Stopping it leaves one line saying what it did over how long, then every error. A pipe, `--quiet` and `--no-tui` get the plain stream, unchanged.

- **`dotsync mappings`**, the headless twin of the Mappings view: one line a mapping with its flags, scope, path and destination, and `--json`.

- **On a terminal, a configuration that cannot be used and `dotsync setup` answer in a labelled block.** A headline behind the level's glyph, then the file looked at, every file read on the way with the one that failed marked, the problem, the lines of the file it is about with the place pointed at, the fix, and a closing line saying nothing was changed. A pipe still gets the lines the earlier versions printed.

- **The footer is fixed slots.** Every key hint takes a slot of equal width, a centred key cap and then its label, with no separator, so the keys stand in the same columns on every view. As the terminal narrows all slots shorten together, to short labels and then to keys alone, and past that hints leave whole by rank; motion and `? keys` never leave.

- **The cockpit draws a read in flight and a read that failed.** Reading again, or fetching the mirror's remote, shows *loading* in the panel title's count slot until it returns. A read that fails says so in the panel with its cause and `R retry`, the slot reading *count unknown*; it was an error that closed the screen.

- **`dotsync status` opens its screen at once and answers keys while it reads.** The list says *loading* until the drift read lands, and stays live through a refresh, a fetch and the read after an apply, with `q` leaving at once; no key acts on rows about to be replaced. A file's content diff is read off the screen too, so a large one shows *loading* in the detail panel instead of freezing the cursor. The drift read asks git once per repository rather than per mapping and per file, about five times faster on a real configuration. See [ADR 0011](docs/architecture/decisions/0011-the-cockpit-reads-off-the-terminal-loop.md) ([#34](https://github.com/dsaenztagarro/dotsync/pull/34)).

- **`dotsync status` shows where machine and mirror disagree, and which way each file leans.** Every two-way mapping is read in both directions; a file that differs is `push`, `pull`, `conflict` or `differs`, with the reason in words. dotsync tells the sides apart from the content each file had when it last synced it, recorded under `$XDG_STATE_HOME/dotsync/`, and on a machine with no record yet from the mirror's git history: a copy equal to an earlier commit of the mirror's file is behind it. Nothing is guessed, and a difference nothing classifies waits for a person. See [ADR 0008](docs/architecture/decisions/0008-classify-drift-against-the-last-synced-content.md) and [the explainer](docs/architecture/drift.md).
- **A mirror repository that would make a sync wrong is called out first.** A mirror behind its git upstream, with uncommitted files, or ahead of its upstream gets one line above the rows saying so, and what to do there when there is something to do. `--fetch`, or `f` in the cockpit, asks the remote first.
- **`dotsync drift`**, the headless twin of that view: one field-ordered line a file and one a repository, `--json`, and an exit code a script can branch on (0 the sides agree, 3 every difference leans, 4 one needs a person).
- **The cockpit shows a file's content diff and applies any file alone.** The detail panel beside or below the list follows the cursor with the row's kind or lean, its mapping and the unified diff of what would change; `d` closes it and `enter` gives it the whole screen. `space` ticks rows, `a` applies the ticked rows or the one under the cursor, `A` all of them, each after a confirmation that counts the files going each way. In a run's Changes view `r` applies a row against the run's direction; in the Drift view `p` and `l` push or pull it. A pull backs up each file it overwrites, and a mapping's hooks run for the files of it that changed. See [ADR 0007](docs/architecture/decisions/0007-the-cockpit-applies-one-file-at-a-time-in-either-direction.md).
- **`dotsync push <path>…` and `dotsync pull <path>…`** narrow a run to files or folders, by absolute path, by the tail of a path, or by a glob.
- **`--diff-content` prints unified diffs** of the modified files. The flag was accepted before and printed nothing.
- **`[vars]` defines the variables a configuration's paths name**, so it no longer depends on a shell profile. The environment still wins over it.
- **`include` takes a list**, a shorthand's **`as`** names its path differently in the mirror, and **`[ui] glyphs`** chooses the plain, Unicode or Nerd Fonts glyph set.
- **`dotsync palette`** prints the colour decisions the screen is drawn with, at the depth this terminal gets.
- **`make design`** vendors the token set from a `dotsync-ds` checkout, stamped with its revision, and regenerates the token module. design tokens vendored from dotsync-ds@9e2f9c1.
- **dotsync warns when a mapping would sync the configuration it just read.** A config that ships itself is both an input to a run and a payload of it: a rule committed to the repo is only delivered by a run governed by the previous rules, so it governs nothing until the run after that — and the preview for the delivering run was computed from the outgoing rules, so it cannot show what the incoming ones will do. The push direction has the mirror-image problem: the live config overwrites the repo copy, reverting an edit made there without listing it as a difference. The new *Config synced by this run* block names the file, the mapping that moves it, and which of the two is happening, in the plain output and the cockpit alike. It reports rather than refuses — a directory mapping can legitimately cover a tree that contains the config. Filesystem outcomes are unchanged. See [the explainer](docs/architecture/config-resolution.md).
- **`dotsync setup --source <path>`** writes a pointer config at a configuration that already lives in your dotfiles repository, so the repo copy is read in place and an edit governs the very next run. The path is recorded absolute: a run started by a LaunchAgent, cron job or systemd unit inherits no shell profile, so the mirror variables a login shell exports are unset there and a `$VAR`-relative pointer would resolve elsewhere — which is why the README example no longer uses one.

### Changed

- **dotsync is a Rust binary.** The cockpit is drawn with `cli-ui`, the ratatui widgets every terminal client of the `cli-ds` design system shares, and painted from the token set `dotsync-ds` generates, so it looks and behaves like the rest of the family by construction. The plain line output and the files a run writes are unchanged, and checked against the Go binary of v0.6.1 by `make parity`. See [ADR 0006](docs/architecture/decisions/0006-port-to-rust-on-the-shared-terminal-widgets.md).
- **The cockpit follows the design system's frame**: one header row, bordered panels, one footer row; the views named in the panel's title; the row count in the title; a kept filter in the title with matched against total; a lasting condition as one warning line above the rows it qualifies; an outcome as a tile in the footer.
- **A configuration that cannot be loaded is a setup screen at a terminal**, naming the cause, the files read on the way to it, and that nothing was changed. The same words still go to standard error, and the exit is still 1.
- **A misspelled configuration key is an error** naming the key and the keys valid in its place. It was ignored, which synced files a typo was meant to exclude.
- **A mapping whose path names an unset variable is skipped as invalid**, with the variable named. It expanded to nothing, rooting the path at `/`.
- **An unset XDG base directory takes its standard default** (`~/.config`, `~/.local/share`, …) where it expanded to nothing. See [ADR 0009](docs/architecture/decisions/0009-a-configuration-is-self-contained-and-strict.md).
- **`watch` reports a copy that failed** and skips a copy whose two files are already equal, which an editor's repeated save events used to print several times.
- **`make gate` is fmt, clippy, test and build**, and `make parity` takes its oracle from `DOTSYNC_ORACLE`.
- **`dotsync setup` refuses to replace an existing config** instead of silently overwriting it. A bootstrap command that destroys a working configuration is the one thing it must not do; remove the file first, or pass `-c` to write elsewhere.
- **The cockpit header and the resolved-options view name the config you actually edit.** Under `source` both showed the pointer — the one file nobody edits. They now show the sourced file, with the pointer and any included base kept as their own rows.

### Removed

- **The Go implementation and its `go install` path.** Its sources and history up to v0.6.1 are kept in the archived [`dotsync-go`](https://github.com/dsaenztagarro/dotsync-go) repository. Build from a clone with `make install`.

## [0.6.1] - 2026-08-27

### Fixed

- **The built binary reported `0.0.0-dev` whatever version it was built from.** `cmd/dotsync` passed its own placeholder into `cli.SetVersion` unconditionally, and only an empty string was ignored, so the placeholder always won over the compiled-in version. An un-injected build now reports the release it was built from; `-ldflags "-X main.version=…"` still overrides it.

## [0.6.0] - 2026-08-27

### Changed

- **The cockpit's Mappings tab shows a `SCOPE` column** instead of repeating each row's `$VAR` root. On a real config `$XDG_CONFIG_HOME_MIRROR` appeared on 20+ rows and distinguished none of them, and 25 of 28 rows had an identical path on both sides. The root each side lives under becomes a column (`config`, `home`, `data`, `cache`, `bin`, or the variable's own name), the paths beneath it are what you read, and a destination is drawn only when it is not the source path again — when no row differs, that column disappears. A row whose sides live under different roots states both (`abs → config`), so the shorter form never implies a symmetry the config does not have, and a table with no variable roots keeps the full paths. Under the folded (narrow) layout, only rows whose destination differs take a second line. See [ADR 0005](docs/architecture/decisions/0005-show-mappings-by-scope-not-by-repeated-root.md).
- **The legend explains the scope column**, and the detail pane still carries the resolved absolute paths for both sides. Filtering matches the full written and resolved paths, so a root that is no longer displayed can still be searched for.

### Fixed

- **A side panel could lose its right border**: the frame added a separator column that the panel's own margin had already accounted for, pushing its last column past the screen edge.

## [0.5.0] - 2026-08-27

The Ruby gem rewritten as a single self-contained Go binary, with an interactive terminal cockpit on top of the ported behavior. Behavioral parity with the Ruby original is verified by a differential harness; non-interactive output is unchanged.

### Added

- **Go implementation of the whole tool** — `paths` (Ruby `PathUtils` semantics), `fsutil`, `model` (`Mapping` matching with a Ruby-compatible `fnmatch`), `engine` (`DirectoryDiffer`), `transfer` (atomic write, symlink preservation, type-conflict handling), `hook`, `manifest`, `config`, `render`, `action`, and a cobra `cli`.
- **`push`, `pull`, `diff`, `status`, `watch`, and `setup`/`init` commands** with the Ruby flag surface, including the deprecated no-op flags and the exit-code contract.
- **Live-sync daemon** (`watch`) built on fsnotify with recursive watching.
- **Interactive cockpit** for `status` and for `diff`/`push`/`pull` in preview mode: aligned mappings with one column per flag, counts in the header, scrolling, incremental filtering, a per-row detail pane, a legend, and a one-line summary printed on exit. Tabs are Mappings/Config for `status`, and Changes/Mappings/Config for the preview commands.
- **`--no-tui` flag and `DOTSYNC_NO_TUI` environment variable** to force classic line output.
- **Differential parity harness** (`script/parity.sh`) running the Ruby oracle and the Go binary over a shared fixture corpus.
- **CI gate** on Linux and macOS: `gofmt`, `go vet`, `go test`, `go build`.

### Changed

- **The cockpit resolves its layout per frame** from the measured content and the terminal size: columns are sized to their content, the detail panel moves beside the list when there is room and stacks below when there is not, rows fold onto two lines on narrow terminals, and decoration yields before content on short ones.
- **The Marshal config cache is dropped**; `DOTSYNC_NO_CACHE` is accepted as a no-op.
- **Default icons are ASCII**, so output is legible on terminals without a Nerd Font; `[icons]` and `[colors]` overrides apply to both renderers.

### Fixed

- **Mapping rows line up.** The classic renderer concatenates flag glyphs of varying width, which pushed each row's `→` to a different column; in the cockpit every flag owns a column.

### Removed

- **Automatic update checks** — the Ruby gem's once-a-day "new version available" notice is not implemented.

[Unreleased]: https://github.com/dsaenztagarro/dotsync/compare/v0.7.0...HEAD
[0.7.0]: https://github.com/dsaenztagarro/dotsync/compare/v0.6.1...v0.7.0
[0.6.1]: https://github.com/dsaenztagarro/dotsync/compare/v0.6.0...v0.6.1
[0.6.0]: https://github.com/dsaenztagarro/dotsync/compare/v0.5.0...v0.6.0
[0.5.0]: https://github.com/dsaenztagarro/dotsync/releases/tag/v0.5.0
