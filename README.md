# dotsync

[![CI](https://github.com/dsaenztagarro/dotsync/actions/workflows/ci.yml/badge.svg)](https://github.com/dsaenztagarro/dotsync/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/License-MIT-yellow.svg)](https://opensource.org/licenses/MIT)

> Manage dotfiles like a boss — keep your dotfiles in sync across machines from a single TOML file.

`dotsync` is a single, self-contained **Rust** binary for synchronizing dotfiles between a machine and a mirror repository, in either direction. At a terminal it opens a full-screen cockpit: where the two sides disagree and which way each file leans, the content diff of the file under the cursor, and one key to send any file either way. Piped or scripted, it prints the same plain lines it always has.

It continues the line of the original Ruby gem ([`dsaenztagarro/dotsync-ruby`](https://github.com/dsaenztagarro/dotsync-ruby)) and of the Go binary up to v0.6.1 (archived at [`dsaenztagarro/dotsync-go`](https://github.com/dsaenztagarro/dotsync-go)): the same configuration, the same plain output, the same files written.

**Key Features:**

- **Bidirectional Sync Mappings**: Define once, sync both ways — eliminates config duplication with `[[sync.mappings]]` syntax.
- **XDG Shorthand DSL**: Concise `[[sync.home]]`, `[[sync.xdg_config]]`, `[[sync.xdg_data]]`, `[[sync.xdg_cache]]`, `[[sync.xdg_bin]]` syntax for common directory patterns.
- **Drift at a glance**: `dotsync status` reads every two-way mapping in both directions and says which files to push, which to pull, and which changed on both sides — the screen to open after switching machines.
- **Per-file content diff**: the cockpit shows what would change inside the file under the cursor; `--diff-content` prints the same as unified diffs.
- **Sync any file alone, either way**: tick rows and apply them from the cockpit, or narrow a run with `dotsync push <path>` / `dotsync pull <path>`.
- **Mirror repository awareness**: a mirror that is behind its git upstream, or holds uncommitted files, is called out before you sync against it.
- **Preview Mode**: See what changes would be made before applying them (dry-run by default).
- **Smart Filtering**: Use `force`, `only`, and `ignore` options — including glob patterns — to precisely control what gets synced.
- **Automatic Backups**: Pull operations create timestamped backups for easy recovery.
- **Live Watching**: Continuously monitor and sync changes in real time with the `watch` command.
- **Config Includes**: Compose configs from a shared base + machine-specific overlays with `include`.
- **Config Source**: Point local config to your dotfiles repo with `source` — changes are visible immediately without syncing, and dotsync warns when a mapping would sync the configuration instead.
- **Post-Sync Hooks**: Run commands automatically after files change (e.g. codesigning, chmod, service reload).
- **Interactive Screen**: On a terminal, `status` and the preview commands open a full-screen cockpit, drawn with the widgets and tokens of the shared terminal design system, that reflows to any window size and falls back to plain line output in pipes, CI, and scripts.
- **Quiet by Default**: Minimal output by default — legends, mappings tables, and env vars are opt-in via `-v` or `--show-*` flags.
- **Invalid Paths Surface**: Broken mappings are reported in a dedicated, always-visible section with a clear reason and fix hint.
- **Auto-Create Destinations**: Missing destination directories can be created with `--create-dest`, or interactively per-mapping during `--apply`.
- **Customizable Output**: Override diff colors and status icons to match your terminal and preferences.
- **Self-contained configuration**: `[vars]` defines the mirror's location in the config itself, and a misspelled key or an unset variable is reported, never silently ignored.
- **Zero Runtime Prerequisites**: A single binary — no interpreter, no gems, nothing to install on the target machine.

## Table of Contents

- [Status](#status)
- [Requirements](#requirements)
- [Installation](#installation)
  - [Trying it alongside the Ruby version](#trying-it-alongside-the-ruby-version)
- [Quick Start](#quick-start)
- [Usage](#usage)
  - [Commands](#commands)
  - [Command Options](#command-options)
  - [Interactive Screen](#interactive-screen)
  - [Switching machines](#switching-machines)
  - [Examples](#examples)
  - [Configuration](#configuration)
    - [Bidirectional Sync Mappings (Recommended)](#bidirectional-sync-mappings-recommended)
    - [Alternative: Unidirectional Mappings](#alternative-unidirectional-mappings)
    - [`force`, `only`, and `ignore` Options in Mappings](#force-only-and-ignore-options-in-mappings)
    - [Post-Sync Hooks](#post-sync-hooks)
    - [Config Includes](#config-includes)
    - [Config Source](#config-source)
    - [Environment Variables](#environment-variables)
  - [Safety Features](#safety-features)
    - [Invalid Paths and Auto-Create](#invalid-paths-and-auto-create)
    - [Confirmation Prompts](#confirmation-prompts)
    - [Automatic Backups](#automatic-backups)
    - [Preview Mode (Dry-Run)](#preview-mode-dry-run)
    - [Error Handling](#error-handling)
    - [Symlink Support](#symlink-support)
  - [Customizing Icons](#customizing-icons)
  - [Customizing Colors](#customizing-colors)
  - [Pro Tips](#pro-tips)
- [Common Use Cases](#common-use-cases)
- [Troubleshooting](#troubleshooting)
- [Development](#development)
- [Architecture](#architecture)
- [Contributing](#contributing)
- [License](#license)

## Status

The engine (path matching, directory diffing, file transfer), the configuration pipeline, and every command are in place, and the plain output and the files a run writes are checked against the Go binary of v0.6.1 with a differential harness (`make parity`).

Not there yet:

- **A Homebrew tap and installers** — an Apple Silicon archive is attached to every release (see [Installation](#installation)); other platforms build from source.
- **Automatic update checks** — the Ruby gem's once-a-day "new version available" notice is not implemented.

## Requirements

- **Runtime:** none beyond `git`, which the drift read uses when your mirror is a git repository.
- **To build from source** (not needed for the prebuilt binary): a Rust toolchain (edition 2024), and SSH access to the private [`cli-ui`](https://github.com/dsaenztagarro/cli-ui) widget crate it builds with.

## Installation

Every release carries a binary for Apple Silicon, with a checksum:

```sh
dir="${XDG_BIN_HOME:-$HOME/.local/bin}"
base=https://github.com/dsaenztagarro/dotsync/releases/latest/download
curl -fsSLO --output-dir /tmp "$base/dotsync-aarch64-apple-darwin.tar.gz"
curl -fsSLO --output-dir /tmp "$base/dotsync-aarch64-apple-darwin.tar.gz.sha256"
(cd /tmp && shasum -a 256 -c dotsync-aarch64-apple-darwin.tar.gz.sha256)
mkdir -p "$dir" && tar -C "$dir" -xzf /tmp/dotsync-aarch64-apple-darwin.tar.gz
```

On any other platform, or to build a branch, install from a clone:

```sh
git clone https://github.com/dsaenztagarro/dotsync.git
cd dotsync
make install          # builds the release binary into $XDG_BIN_HOME (or ~/.local/bin)
dotsync --version
```

Override the destination with `make install PREFIX=/usr/local/bin`.

It reads the **same** configuration earlier versions do — `$DOTSYNC_CONFIG`, else `~/.config/dotsync.toml` — and every command previews by default, so trying it against an existing setup writes nothing until you pass `--apply` or confirm an apply in the cockpit.

> [!NOTE]
> Three things are stricter than in earlier versions, on purpose: a misspelled configuration key is an error, a mapping whose path names an unset variable is skipped as invalid, and an unset XDG base directory takes its default (`~/.config`, …) instead of expanding to nothing. See [ADR 0009](docs/architecture/decisions/0009-a-configuration-is-self-contained-and-strict.md).

## Quick Start

1. **Generate a starter configuration:**
   ```sh
   dotsync setup
   ```
   This writes `~/.config/dotsync.toml` with example mappings.

2. **Edit the configuration** (`~/.config/dotsync.toml`) to describe your dotfile mappings using bidirectional sync:
   ```toml
   # Sync your shell config
   [[sync.home]]
   path = ".zshenv"

   # Sync XDG config directories
   [[sync.xdg_config]]
   only = ["nvim", "alacritty", "zsh", "git"]
   force = true
   ```

3. **Preview your changes** (dry-run mode):
   ```sh
   dotsync pull   # Preview pulling from repo to local
   dotsync push   # Preview pushing from local to repo
   ```
   This shows what would change without modifying any files.

4. **Apply changes** when you are ready:
   ```sh
   dotsync pull --apply   # Apply repo -> local
   dotsync push --apply   # Apply local -> repo
   ```

## Usage

### Commands

> [!IMPORTANT]
> By default, both `push` and `pull` run in **preview mode** (dry-run): they show what would change without modifying any files. To apply changes you **must** pass `--apply` (`-a`).

- **push** — Transfer dotfiles from your local machine to the mirror/repository.
  ```sh
  dotsync push [flags]
  dotsync push --apply [flags]
  ```

- **pull** — Synchronize dotfiles from the mirror/repository to your local machine. `pull --apply` first writes a timestamped backup of the files it is about to overwrite (see [Automatic Backups](#automatic-backups)).
  ```sh
  dotsync pull [flags]
  dotsync pull --apply [flags]
  ```

- **watch** — Continuously monitor your mapping sources and live-sync changes local -> mirror until interrupted (Ctrl+C). It watches the source side of every valid `[[sync.*]]`/`[[push.mappings]]` mapping plus any `[[watch.mappings]]`, recursing into subdirectories and picking up newly created ones. It supports the same output flags as push/pull and honours `--create-dest` at startup, but never prompts interactively — the daemon loop must not block on input. On an interactive terminal it is a screen: the events newest first, each with its time and a file copied again right after itself counted on one row, beside the mappings it listens to; `ctrl+c` or `q` stops it and leaves one line saying what it did, then every error. A pipe, `--quiet` and `--no-tui` get the plain stream.
  ```sh
  dotsync watch [flags]
  ```

- **setup** (alias **init**) — Write a starter configuration file to `~/.config/dotsync.toml` (or the path given with `-c`).
  ```sh
  dotsync setup
  dotsync init
  ```

- **status** — Where machine and mirror disagree, the mappings, and the configuration. On a terminal this opens the [interactive screen](#interactive-screen) on its **Drift** view; piped, it prints the resolved configuration and mappings.
  ```sh
  dotsync status
  dotsync status --fetch      # ask the mirror's git remote first
  ```

- **diff** — Preview local -> mirror changes (a convenient alias for `push` in preview mode). On a terminal this opens the [interactive screen](#interactive-screen) on its **Changes** view.
  ```sh
  dotsync diff
  dotsync diff --diff-content   # unified diffs of the modified files
  ```

- **drift** — The headless twin of the Drift view: one line a file the two sides disagree on, then one line a mirror repository. See [Switching machines](#switching-machines).
  ```sh
  dotsync drift [--json] [--fetch]
  ```

- **mappings** — The headless twin of the Mappings view: one line a mapping, its flags (`!` force, `>` only, `x` ignore, `@` hooks, `?` invalid, `-` for none), its scope, its path and its destination, `-` when that is the path again under the other root.
  ```sh
  dotsync mappings [--json]
  ```

- **palette** — Print the colour decisions the screen is drawn with, at the depth this terminal gets.
  ```sh
  dotsync palette [--json]
  ```

`push`, `pull` and `diff` take **paths** that narrow the run to those files or folders, on either side, by absolute path, by the tail of a path, or by a glob:

```sh
dotsync pull nvim/init.lua --apply      # pull one file
dotsync push ~/.config/zsh --apply      # push one folder
dotsync diff '*.lua'                    # preview only the Lua files
```

### Command Options

`push`, `pull`, `diff`, `status`, and `watch` accept the following flags.

**Sync options:**

- `-a, --apply` — Apply changes (without this, commands run in preview mode).
- `--dry-run` — Explicitly run in preview mode (the default; useful for clarity in scripts). If combined with `--apply`, `--dry-run` wins.
- `-y, --yes` — Skip confirmation prompts and auto-confirm (also skips the per-mapping prompt for creating missing destinations).
- `--create-dest` — Create any missing destination directories (see [Invalid Paths and Auto-Create](#invalid-paths-and-auto-create)).
- `--force-hooks` — Run post-sync hooks even when no files changed.
- `-c, --config PATH` — Use a custom config file path.

**Output control** (output is quiet by default — only the differences section and the always-visible invalid-paths section are shown):

- `-v, --verbose` — Show all sections (options, env vars, legends, mappings table).
- `-q, --quiet` — Suppress the differences section (invalid paths are still shown; also skips the confirmation prompt).
- `--legend` — Show the mappings and differences legends.
- `--show-mappings` — Show the mappings table.
- `--show-env` — Show the referenced environment variables.
- `--show-options` — Show the resolved options.
- `--only-config` — Show only the config/options and mappings (no differences).
- `--only-mappings` — Show only the mappings table.
- `--only-diff` — Show only the differences section (this is the default view).
- `--diff-content` — Print a unified content diff of each modified file after the differences.
- `--fetch` — Ask the mirror's git remote what it has before reading, so "behind" is true as of now.
- `--no-tui` — Print classic line output instead of the [interactive screen](#interactive-screen).

**General:**

- `--trace` — Print full error traces (for debugging).
- `--version` — Print the version.
- `-h, --help` — Show help for a command.

> [!NOTE]
> The pre-migration `--no-legend`, `--no-config`, `--no-mappings`, `--no-diff-legend`, and `--no-diff` flags are accepted as silent no-ops for backwards compatibility — those sections are hidden by default now, so the flags no longer do anything. `--diff-content` is likewise accepted but not yet implemented (see [Status](#status)).

### Interactive Screen

On an interactive terminal, `status`, `diff`, `push`, and `pull` (in preview mode) open a full-screen cockpit instead of printing lines.

```
dotsync  ›  status                                   1 push · 2 pull · 1 conflict
┏ 4 files · DRIFT · mappings · config ━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━┓
┃ ! the mirror is 2 commits behind origin/main — pull the repository first       ┃
┃   [ ] conflict $XDG_CONFIG_HOME/zsh/.zshrc                                     ┃
┃   [ ] push     $XDG_CONFIG_HOME/zsh/aliases.zsh                                ┃
┃ ▌ [ ] pull     $XDG_CONFIG_HOME/nvim/init.lua                                  ┃
┃   [ ] pull     $XDG_CONFIG_HOME/zsh/remote-only.zsh                            ┃
┗━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━┛
┌ detail · d closes ─────────────────────────────────────────────────────────────┐
│ path     $XDG_CONFIG_HOME/nvim/init.lua                                        │
│ lean     pull — the mirror is ahead; a pull would carry it to the machine      │
│ why      the mirror changed since the last sync                                │
│ mapping  config  nvim                                                          │
│                                                                                │
│ diff     @@ -1 +1,2 @@                                                         │
│           set number                                                           │
│          +set relativenumber                                                   │
└────────────────────────────────────────────────────────────────────────────────┘
  j/k   move   space  tick     a    apply   p/l   send     /    filter   ?    keys
```

**The frame** is one header row, a body of bordered panels and one footer row. The header names the command and the configuration file, and carries counts that stand on every view, each spelled with its word: the changes by kind, or how many files lean each way, and how many mappings are invalid. The main panel's title counts its rows, `4 files` or `12 changes`.

**The views** are named after the panel's title, the one shown in capitals:

- `status` has **Drift**, **Mappings** and **Config**. Drift lists every file the two sides of a two-way mapping disagree on, with the direction it leans and why.
- `diff`, `push` and `pull` have **Changes**, **Mappings** and **Config**. Changes lists every pending addition, modification and removal of that run, and on a pull the orphans an `only` filter left behind.
- **Mappings** shows each mapping **by scope**: the `$VAR` root both sides live under becomes a column (`config` is `$XDG_CONFIG_HOME` ↔ `$XDG_CONFIG_HOME_MIRROR`), and a destination is drawn only when it is not the source path again. Each flag has its own column.
- **Config** lists the resolved options, every variable the mappings name with the value it resolves to and where that value comes from, the mirror's git repositories, and the hooks a run would fire.

**The detail panel** follows the cursor: the row's path, its kind or the way it leans and what that means, the mapping it belongs to and, for a file, the unified diff of what would change. It sits beside the list when the list leaves room, as wide and as tall as its own rows, and below it otherwise; `d` closes it and opens it again, and `enter` gives it the whole screen, scrollable.

**Applying.** Tick rows with `space`, then `a` applies the ticked rows, or the row under the cursor when none is ticked; `A` applies every row. A confirmation states how many files go each way and how many are left alone, and only `y` proceeds; any other key cancels. A pull backs up each file it overwrites first, and a mapping's hooks run for the files of it that changed. When a write or a hook fails, the screen holds every failure with its cause, and what a failed hook printed, until a key is pressed.

- In **Changes**, `r` sends a row *against* the run's direction: on a push it keeps the mirror's version of a file instead.
- In **Drift**, `a` sends each row the way it leans and leaves a `conflict` or `differs` row alone; `p` and `l` send the row as a push or a pull, whichever way it leans.

**Keys**

| Key | Action |
| --- | --- |
| `j` / `k`, `↓` / `↑` | move the cursor |
| `g` / `G`, `home` / `end` | first / last row |
| `tab` / `shift+tab`, `1`–`4` | next / previous view, or a view by its place |
| `/` | filter the view; `enter` keeps the query, `esc` clears it |
| `d` | close or open the detail panel |
| `enter` | the row's detail and content diff, full screen; `esc` returns |
| `space` | tick the row for the next apply |
| `a` / `A` | apply the ticked rows (or the cursor's) / every row |
| `r` | Changes: apply against the run's direction |
| `p` / `l` | Drift: push / pull the row |
| `R` / `f` | read again / fetch the mirror's remote, then read again |
| `?` | the key list and the legend of marks |
| `q`, `ctrl+c` | quit (a one-line summary is printed on exit) |

**When it does *not* open** (plain line output is used instead, unchanged):

- stdout or stdin is not a terminal — a pipe, a redirect, a subshell capture;
- `--apply`, `--quiet`, or `--yes` was passed;
- `--no-tui` or `DOTSYNC_NO_TUI=1`;
- `CI` is set, or `TERM` is unset or `dumb`.

**Colour and glyphs** come from the shared terminal design system's token set. Colour is drawn in truecolor or 256 colours as the terminal claims, and not at all when `NO_COLOR` is set. The marks are plain characters by default; `[ui] glyphs = "nerd"` switches to Nerd Fonts icons. Your `[icons]` and `[colors]` overrides apply on top — see [Customizing Icons](#customizing-icons) and [Customizing Colors](#customizing-colors).

### Switching machines

After working on another machine, `dotsync status` answers the question a push or a pull preview cannot: which side is ahead, file by file.

| A row says | Because | What `a` does |
| --- | --- | --- |
| `push` | the file changed on this machine since dotsync last synced it, or only this machine has it | sends it to the mirror |
| `pull` | it changed in the mirror since the last sync, only the mirror has it, or this machine's copy equals an earlier commit of the mirror's | brings it onto this machine |
| `conflict` | it changed on both sides since the last sync | nothing — read the diff, then `p` or `l` |
| `differs` | the two copies differ and nothing says which side moved | nothing — read the diff, then `p` or `l` |

dotsync knows which side moved because it records the content each file had when it last synced it (under `$XDG_STATE_HOME/dotsync/`). On a machine with no such record yet, it asks the mirror's git history instead.

When the mirror is a git repository, a line above the rows says what to do to the repository first:

- *behind its upstream* — `git pull` there before a `dotsync pull`, or you install stale files (pass `--fetch`, or press `f`, to check against the remote as of now);
- *uncommitted files*, or *ahead of its upstream* — commit and push, or the other machines never see what you pushed with dotsync.

The same read is scriptable:

```sh
dotsync drift            # <lean> <held-by> <machine path> <mirror path> <reason>
dotsync drift --json
dotsync drift --fetch && echo "nothing to sync"
```

`drift` exits `0` when the two sides agree, `3` when they differ and every difference leans one way, and `4` when at least one needs a person to pick a direction.

### Examples

```sh
# Setup and inspection
dotsync setup                      # Create the initial config file
dotsync setup --source <path>      # Point at a config that lives in your dotfiles repo
dotsync init                       # Same as setup (alias)
dotsync status                     # View the resolved configuration

# Preview changes (dry-run, quiet by default)
dotsync pull                       # Preview pull changes
dotsync push                       # Preview push changes
dotsync diff                       # Quick preview (alias for push)
dotsync pull -v                    # Preview with full output (legends, mappings, env vars)
dotsync pull --show-mappings       # Quiet + add the mappings table

# Apply changes
dotsync pull --apply               # Apply; prompts to create missing destinations
dotsync pull --create-dest -ay     # Apply, auto-create missing dests, no prompts
dotsync push -ay                   # Apply without confirmation (--apply + --yes)

# Custom configuration files
dotsync -c ~/work-dotfiles.toml push
dotsync --config ~/.config/personal.toml pull

# Scripted / unattended
dotsync pull --apply --yes --create-dest -q

# Live sync
dotsync watch                      # Watch with default (quiet) output
dotsync watch -v                   # Watch with full startup output
dotsync watch --create-dest        # Create missing dests at startup, then watch
```

### Configuration

dotsync uses a TOML configuration file to define mappings between your local machine and your dotfiles repository. By default it reads `~/.config/dotsync.toml`; override the path with `$DOTSYNC_CONFIG` or the `-c/--config` flag. The recommended approach is **bidirectional sync mappings**, which eliminate duplication and keep the config clean.

> [!TIP]
> Set up mirror environment variables for a cleaner configuration:
> ```sh
> # Add to your ~/.zshrc or ~/.bashrc
> export DOTFILES_DIR="$HOME/Code/dotfiles"
> export XDG_CONFIG_HOME_MIRROR="$DOTFILES_DIR/xdg_config_home"
> export XDG_DATA_HOME_MIRROR="$DOTFILES_DIR/xdg_data_home"
> export HOME_MIRROR="$DOTFILES_DIR/home"
> ```

#### Bidirectional Sync Mappings (Recommended)

Use `[[sync]]` mappings to define paths that sync in both directions. This is the **preferred approach** because it eliminates duplication between push and pull configurations.

##### XDG Shorthand Syntax

The most concise way to define mappings for standard XDG directories:

```toml
# Sync home directory files
[[sync.home]]
path = ".zshenv"

# Sync multiple configs from XDG_CONFIG_HOME
[[sync.xdg_config]]
only = ["alacritty", "git", "zsh", "starship.toml"]
force = true

# Sync a specific config with custom options
[[sync.xdg_config]]
path = "nvim"
force = true
ignore = ["lazy-lock.json"]

# Sync XDG data directories
[[sync.xdg_data]]
path = "git"
force = true
```

**Supported shorthands:**

| Shorthand | Local | Remote |
|-----------|-------|--------|
| `sync.home` | `$HOME` | `$HOME_MIRROR` |
| `sync.xdg_config` | `$XDG_CONFIG_HOME` | `$XDG_CONFIG_HOME_MIRROR` |
| `sync.xdg_data` | `$XDG_DATA_HOME` | `$XDG_DATA_HOME_MIRROR` |
| `sync.xdg_cache` | `$XDG_CACHE_HOME` | `$XDG_CACHE_HOME_MIRROR` |
| `sync.xdg_bin` | `$XDG_BIN_HOME` | `$XDG_BIN_HOME_MIRROR` |

**Options:**

- `path` (optional): Relative path within the directory. If omitted, syncs the entire directory.
- `force`, `only`, `ignore`, `hooks`: All standard mapping options are supported.

##### Explicit Sync Syntax

For custom paths that do not follow XDG conventions, use explicit `[[sync.mappings]]` entries with `local` and `remote` keys:

```toml
[[sync.mappings]]
local  = "$XDG_CONFIG_HOME/nvim"
remote = "$XDG_CONFIG_HOME_MIRROR/nvim"
force  = true
ignore = ["lazy-lock.json"]

[[sync.mappings]]
local  = "$HOME/.zshenv"
remote = "$HOME_MIRROR/.zshenv"

# Sync the config file itself to a different name in the repo.
# Prefer the Config Source section below — see the note after this block.
[[sync.mappings]]
local  = "$XDG_CONFIG_HOME/dotsync.toml"
remote = "$XDG_CONFIG_HOME_MIRROR/dotsync/dotsync.macbook.toml"
```

> **A configuration that syncs itself is both an input to a run and a payload of it.**
> A rule committed to the repo is only *delivered* by a pull that ran under the previous rules, so it governs nothing until the run after that — and the preview cannot show what the incoming rules will do, because the plan was computed from the outgoing ones.
> In the other direction a push copies the live config out over the repo copy, reverting an edit made there without listing it as a difference.
>
> dotsync reports this as a **"Config synced by this run"** warning rather than refusing it, since a directory mapping can legitimately cover a tree that happens to contain the config.
> [Config Source](#config-source) avoids the situation entirely and is the recommended arrangement; use the mapping above only when you cannot point at a repo-resident config.

**How it works:**

- `local` is your local machine path; `remote` is the path in your dotfiles repository.
- For **push**: `local` -> `remote`. For **pull**: `remote` -> `local`.
- All standard options (`force`, `only`, `ignore`, `hooks`) are supported.

#### Alternative: Unidirectional Mappings

For asymmetric scenarios where push and pull need different configurations, use separate `[[push.mappings]]`, `[[pull.mappings]]`, and `[[watch.mappings]]` sections with `src`/`dest` keys:

```toml
# Pull from repo to local (repo -> local)
[[pull.mappings]]
src  = "$XDG_CONFIG_HOME_MIRROR/nvim"
dest = "$XDG_CONFIG_HOME/nvim"
force = true
ignore = ["lazy-lock.json"]

# Push from local to repo (local -> repo)
[[push.mappings]]
src  = "$XDG_CONFIG_HOME/alacritty"
dest = "$XDG_CONFIG_HOME_MIRROR/alacritty"
only = ["alacritty.toml", "themes"]

# Watch-only target for live syncing
[[watch.mappings]]
src  = "$XDG_CONFIG_HOME/nvim"
dest = "$XDG_CONFIG_HOME_MIRROR/nvim"
```

> [!NOTE]
> You can mix `[[sync.mappings]]`, XDG shorthands, and `[[push/pull/watch.mappings]]` in the same file. Each command reads the `[[sync.*]]` mappings plus the mappings for its own direction (`push`/`pull`/`watch`). Use bidirectional sync for symmetric mappings and unidirectional for special cases.

#### `force`, `only`, and `ignore` Options in Mappings

Each mapping entry supports the following options.

##### `force`

A boolean. When `true`, files in the destination that do not exist in the source are **removed**, keeping the destination an exact mirror of the source. Combined with `only`, only files matching the `only` filter are managed (others are left untouched).

```toml
[[sync.xdg_config]]
path = "nvim"
force = true
ignore = ["lazy-lock.json"]
```

##### `only`

An array of relative paths or glob patterns to **selectively** transfer from the source. Paths are relative to the source directory; parent directories are created as needed; everything else in the source is skipped.

```toml
# Whole subdirectories
[[sync.xdg_config]]
only = ["nvim", "alacritty", "zsh"]

# Specific files
[[sync.xdg_config]]
path = "alacritty"
only = ["alacritty.toml", "rose-pine.toml"]

# Files inside nested directories (parents auto-created)
[[sync.xdg_config]]
only = ["bundle/config", "ghc/ghci.conf", "cabal/config"]

# Glob patterns
[[sync.home]]
path = "Library/LaunchAgents"
only = ["local.*.plist"]
```

Supported glob characters: `*` (any sequence), `?` (any single character), and `[charset]` (any character in the set). Globs can be mixed with exact paths in the same `only` array.

On **pull**, `only` mappings also clean up **orphans** — files a previous pull placed in the destination that are no longer in the source (and no longer match the filter) are removed, tracked via a small manifest. This does not apply when `force = true` (force already mirrors the whole directory).

##### `ignore`

An array of relative paths or patterns to **exclude** during transfer:

```toml
[[sync.xdg_config]]
path = "nvim"
ignore = ["lazy-lock.json", "plugin/packer_compiled.lua"]
```

Combining options:

```toml
[[sync.xdg_config]]
path = "nvim"
only = ["lua", "init.lua"]
ignore = ["lua/plugin/packer_compiled.lua"]
force = true
```

This transfers only `lua/` and `init.lua`, excludes `lua/plugin/packer_compiled.lua` even though it is under `lua/`, and removes destination files that are not in the source.

> [!NOTE]
> When `ignore` and `only` both match a path, `ignore` wins. These options apply when the source is a directory, for both `push` and `pull`.

#### Post-Sync Hooks

Hooks run shell commands automatically after a mapping's files are transferred. They execute only when files actually changed (unless `--force-hooks` is given) and only under `--apply`; in preview mode they are shown as a "Hooks to run" preview. A failing hook logs an error but never aborts the remaining hooks or mappings.

##### Hook Types

| Hook | Runs | Valid in |
|------|------|----------|
| `post_sync` | after sync in both directions | `[[sync.*]]` mappings |
| `post_push` | only after push | `[[sync.*]]` and `[[push.mappings]]` |
| `post_pull` | only after pull | `[[sync.*]]` and `[[pull.mappings]]` |

For `[[sync.*]]` mappings, hooks resolve by direction: **push** runs `post_sync` + `post_push`; **pull** runs `post_sync` + `post_pull`.

##### Template Variables

| Variable | Expands to |
|----------|------------|
| `{files}` | Shell-quoted paths of the changed destination files |
| `{src}` | The mapping's source path |
| `{dest}` | The mapping's destination path |

##### Examples

```toml
# Single command (shorthand mapping)
[[sync.xdg_bin]]
force = true
hooks = { post_sync = "codesign -s - {files}" }

# Multiple commands (explicit sync)
[[sync.mappings]]
local  = "$XDG_CONFIG_HOME/scripts"
remote = "$XDG_CONFIG_HOME_MIRROR/scripts"
hooks = { post_sync = ["codesign -s - {files}", "chmod 700 {files}"], post_pull = "launchctl kickstart -k gui/$(id -u)/com.example.service" }

# Unidirectional mapping with a table form
[[pull.mappings]]
src  = "$DOTFILES_DIR/scripts"
dest = "$HOME/Scripts"

[pull.mappings.hooks]
post_pull = ["codesign -s - {files}", "chmod 700 {files}"]
```

#### Config Includes

Use `include` to compose a config from a shared base file and a machine-specific overlay, eliminating duplication when multiple machines share most of their mappings.

```toml
# dotsync.mbp_personal.toml (overlay — only the delta)
include = "dotsync.base.toml"

[[sync.xdg_config]]
path = "claude"
only = ["settings.json", "instructions", "commands"]
```

```toml
# dotsync.base.toml (shared across all machines)
[[sync.home]]
path = ".zshenv"

[[sync.xdg_config]]
only = ["alacritty", "git", "nvim", "zsh"]
force = true
```

**Merge semantics:**

| Type | Behavior |
|------|----------|
| Arrays (`[[array-of-tables]]`) | Concatenate (base first, then overlay) |
| Tables (`[table]`) | Recursive deep merge (overlay wins on leaves) |
| Scalars | Overlay wins |

**Rules:**

- The `include` path is resolved relative to the overlay file's directory.
- Chained includes (an included file that itself has `include`) are not supported.
- The `include` key is consumed and does not appear in the merged config.

`include` also takes a list; the files merge in the order written, then the including file on top:

```toml
include = ["dotsync.base.toml", "dotsync.work.toml"]
```

#### Config Source

Use `source` to point your local config at the authoritative copy in your dotfiles repository. Instead of syncing the config file back and forth, dotsync reads it directly from the repo, so changes take effect immediately — no pull needed.

```toml
# ~/.config/dotsync.toml (a thin pointer that never changes)
source = "/Users/you/Code/dotfiles/xdg_config_home/dotsync/dotsync.mbp_personal.toml"
```

Write it with `dotsync setup --source <path>`, which expands the path and records it absolute.
An absolute path matters for unattended runs: a LaunchAgent, cron job or systemd unit inherits no shell profile, so the mirror variables a login shell exports are not set and a `$VAR`-relative pointer resolves somewhere else.

```toml
# The real config in the repo (may itself use `include`)
include = "dotsync.base.toml"

[[sync.xdg_config]]
path = "nvim"
force = true
ignore = ["lazy-lock.json"]
```

**Rules:**

- `source` must be the **only** key in the pointer file.
- The source file may use `include` to compose with a base (resolved relative to the source file).
- Chained sources (a source file pointing at another source) are not supported.
- Environment variables are expanded in the `source` path — but see the note above on writing it absolute.
- Because the configuration is never copied, none of it appears in a sync, and an edit governs the very next run.

This makes per-machine setup a one-liner: each machine's `~/.config/dotsync.toml` points at its own overlay in the repo.

```
dotfiles/xdg_config_home/dotsync/
  dotsync.base.toml            # shared mappings, hooks
  dotsync.mbp_personal.toml    # include + personal-only mappings
  dotsync.mbp_work.toml        # include + work-only mappings
  dotsync.mac_mini.toml        # include + mac-mini-only mappings
```

#### Variables (`[vars]`)

Mappings name roots such as `$XDG_CONFIG_HOME_MIRROR`. Define them in the configuration and it no longer depends on a shell profile — a run started by a scheduler, or on a machine not set up yet, still finds the mirror:

```toml
[vars]
XDG_CONFIG_HOME_MIRROR = "~/Code/dotfiles/xdg_config"
HOME_MIRROR            = "~/Code/dotfiles/home"
```

A value may use `~` and variables the environment already has. **The environment wins**: a variable your shell exports is never replaced by the configuration's value. The five XDG base directories take their standard defaults when unset (`XDG_CONFIG_HOME` is `~/.config`, and so on). A variable nothing defines makes the mappings that name it invalid, with the variable named — never a path silently rooted at `/`.

#### One file, another name in the mirror (`as`)

A shorthand's `as` names its path differently on the mirror side, for a file kept once per machine:

```toml
[[sync.xdg_config]]
path = "mise/conf.d/machine.toml"
as   = "mise/conf.d/laptop.toml"
```

#### Strict keys

A key dotsync does not know is an error that names it and the keys valid in its place, at the top level, in `[sync]`, and in every mapping. A typo such as `ingore` used to be skipped silently, syncing the files it was meant to exclude.

#### Environment Variables

- `DOTSYNC_CONFIG` — overrides the default config path (`~/.config/dotsync.toml`).
- `NO_COLOR` — disables ANSI color in output (color is also disabled automatically when stdout is not a TTY).
- Mirror variables such as `$HOME_MIRROR`, `$XDG_CONFIG_HOME_MIRROR`, etc. — referenced from your mappings and expanded at load time.
- `DOTSYNC_NO_TUI` — set to any value to disable the [interactive screen](#interactive-screen) everywhere, the same as passing `--no-tui`.
- `DOTSYNC_NO_CACHE` — keeps nothing on disk between reads: the mirror's history is walked on every drift read instead of answered from `$XDG_STATE_HOME/dotsync/history.json`. dotsync parses TOML directly and keeps no config cache either way.

### Safety Features

dotsync includes several mechanisms to prevent accidental data loss.

#### Invalid Paths and Auto-Create

A mapping is **invalid** when one of the following holds:

| Reason | Meaning | Fix hint shown |
|--------|---------|----------------|
| `source does not exist` | The source path is missing — a config error, or the repo has not been pulled yet | `check config or pull first` |
| `destination directory does not exist` | The destination directory does not exist locally yet (common when a mapping was added on another machine) | `--create-dest` |
| `source and destination are the same` | `src` and `dest` resolve to the same path | `check config` |
| `source and destination are nested` | One path is inside the other | `check config` |

Invalid mappings are reported in a dedicated **Invalid Paths** section that is **always shown** — even under `--quiet` — listing the source, destination, the specific reason, and the fix hint:

```
Invalid Paths (2):
  ~/dotfiles/.config/foo -> ~/.config/foo
    destination directory does not exist · fix: --create-dest
  ~/dotfiles/missing -> ~/elsewhere
    source does not exist · fix: check config or pull first
```

Invalid mappings are silently skipped during sync — but you never miss the report.

**Fixing missing destinations.** For `destination directory does not exist`, the destination (for a directory source) or its parent (for a file source) can be created automatically:

- **Flag mode** — create everything fixable, non-interactively:
  ```sh
  dotsync pull --create-dest --apply -y
  ```
- **Interactive mode** — prompt per-mapping during `--apply`:
  ```sh
  dotsync pull --apply
  # Missing destination directories:
  #   Create ~/.config/foo? [y/N/a/q] y
  #   Create ~/.local/share/bar? [y/N/a/q] a   # create all remaining
  ```
  Answers: `y` create this one, `n` skip, `a` create all remaining, `q` stop prompting.
- **Dry-run** — just lists what is invalid; no filesystem changes.

`watch` honours `--create-dest` at startup but never prompts.

#### Confirmation Prompts

Before applying changes, dotsync shows the differences, then asks for explicit confirmation:

```
About to modify 15 file(s).
Continue? [y/N] y
```

It only proceeds on `y`. Bypass the prompt with `-y/--yes` (or `-q/--quiet`, which also suppresses output). No prompt is shown when there are no differences.

#### Automatic Backups

When you run `pull --apply` and there are differences, dotsync first backs up the destination files it is about to overwrite:

- Backups are written under `$XDG_DATA_HOME/dotsync/backups/` (default `~/.local/share/dotsync/backups/`), in a timestamped directory `YYYYMMDDHHMMSS/`.
- Only the **10 most recent** backups are kept; older ones are purged.
- Backups are created only when there are actual differences.

To restore:

```sh
ls -la ~/.local/share/dotsync/backups/
cp -r ~/.local/share/dotsync/backups/20260814143022/* ~/.config/
```

#### Preview Mode (Dry-Run)

All `push` and `pull` commands run in preview mode by default: they show exactly what would change without modifying files. Pass `--apply` to make changes, or `--dry-run` for explicit clarity in scripts.

#### Error Handling

Transfer errors are reported per-mapping with an actionable hint, and processing continues with the remaining mappings:

- **Permission denied** — `Try: chmod +w <path> or check file permissions`
- **Disk full** — `Free up disk space and try again`
- **Symlink error** — `Check that symlink target exists and is accessible`
- **Type conflict** — `Cannot overwrite directory with file or vice versa`

#### Symlink Support

dotsync handles symbolic links correctly: it preserves symlink targets (absolute and relative), copies files atomically (temp file + rename) preserving the source's mode, and detects type conflicts (e.g. file vs. directory) with a clear error rather than clobbering.

### Customizing Icons

Pick a whole glyph set first, then override single marks if you want to:

```toml
[ui]
glyphs = "nerd"   # "ascii" (default), "unicode" or "nerd" (needs a Nerd Font)
```

The status glyphs prefixing each mapping and diff line are overridable via an `[icons]` table in your config. The **defaults are plain ASCII** so output is legible on any terminal; override them with Nerd Font glyphs, emoji, or anything else — or set an icon to `""` to hide it.

```toml
[icons]
# Mapping status icons
force   = "!"    # source overwrites destination (force)
only    = ">"    # filtered by the 'only' whitelist
ignore  = "x"    # filtered by the 'ignore' blacklist
invalid = "?"    # invalid mapping
hook    = "@"    # post-sync hooks configured

# Diff status icons
diff_created = "+"   # created/added file
diff_updated = "~"   # updated/modified file
diff_removed = "-"   # removed/deleted file
```

| Key | Default | Purpose |
|-----|---------|---------|
| `force` | `!` | Force deletion enabled |
| `only` | `>` | `only` whitelist active |
| `ignore` | `x` | `ignore` blacklist active |
| `invalid` | `?` | Invalid mapping |
| `hook` | `@` | Post-sync hooks configured |
| `diff_created` | `+` | File created |
| `diff_updated` | `~` | File updated |
| `diff_removed` | `-` | File removed |

### Customizing Colors

Diff-line colors are 256-color palette indices, overridable via a `[colors]` table:

```toml
[colors]
diff_additions     = 34   # created/added files   (default 34)
diff_modifications = 36   # updated/modified files (default 36)
diff_removals      = 88   # removed/deleted files  (default 88)
```

Color is emitted only to a TTY, and is suppressed entirely when `NO_COLOR` is set or output is piped.
In the cockpit the three change kinds take the design system's colours unless you set these; in plain output the defaults above stand.

### Pro Tips

- **Preview before applying.** Always run without `--apply` first (`dotsync pull`, or `dotsync diff` for a quick push preview), review, then apply.
- **Inspect config with `status`.** `dotsync status` shows the resolved configuration and mappings without touching the filesystem.
- **Multiple config files.** Use `-c` to keep separate configs for work, personal, and per-machine setups:
  ```sh
  dotsync -c ~/work-dotfiles.toml push --apply
  dotsync --config ~/.config/personal.toml pull --apply
  ```
- **Unattended runs.** Combine `--apply`, `--yes`, `--create-dest`, and `--quiet` for CI or scripts:
  ```sh
  dotsync pull --apply --yes --create-dest --quiet
  ```
- **Quiet vs. verbose.** Output is quiet by default (differences + invalid paths). Opt into detail:
  ```sh
  dotsync pull -v                # everything (options, env vars, legends, mappings)
  dotsync pull --show-mappings   # quiet + mappings table
  dotsync pull --legend          # quiet + legends only
  ```

## Common Use Cases

### Neovim

```toml
[[sync.xdg_config]]
path = "nvim"
force = true
ignore = ["lazy-lock.json", ".luarc.json"]
```

### Terminal emulator (Alacritty)

```toml
[[sync.xdg_config]]
path = "alacritty"
only = ["alacritty.toml", "themes"]
```

### Shell configuration

```toml
[[sync.home]]
path = ".zshenv"

[[sync.xdg_config]]
path = "zsh"
ignore = [".zsh_sessions", ".zsh_history", ".zcompdump"]
```

### Many directories at once

```toml
[[sync.xdg_config]]
only = ["nvim", "alacritty", "git", "zsh", "tmux", "starship.toml"]
force = true
```

### Per-machine configuration

Use `include` to share a base config across machines, with each machine adding only its delta (see [Config Includes](#config-includes) and [Config Source](#config-source)). Select a config explicitly with `-c`:

```sh
dotsync -c ~/.config/dotsync/dotsync.macbook.toml push --apply
```

## Troubleshooting

### Icons appear as boxes or question marks

The default icons are ASCII, so this is unusual — but if you have overridden them with Nerd Font glyphs, install a [Nerd Font](https://www.nerdfonts.com/) and configure your terminal to use it, or set plain-ASCII/emoji values in the `[icons]` table (see [Customizing Icons](#customizing-icons)).

### "Config synced by this run"

One of your mappings copies a file that dotsync read its own configuration from.
That is allowed, but it means a rule reaches the machine one run later than you expect, and the preview for the run that delivers it was computed from the *outgoing* rules, so it cannot show what the incoming ones will do.
In the push direction it means the live config overwrites the repo copy, quietly reverting an edit made there.

The warning names the file, the mapping that moves it, and which of the two is happening.
The fix is [Config Source](#config-source): point `~/.config/dotsync.toml` at the repo copy so the configuration is read in place and never travels.
If you are already using `source` and the sourced file is itself inside a mapping, exclude it with `ignore` or keep it outside the synced tree.

### Changes are not being applied

`push`/`pull` run in preview mode by default. Add `--apply`:

```sh
dotsync pull --apply
dotsync push --apply
```

### Permission denied errors

Ensure you have write permission for the destination directories (`ls -la ~/.config`), and map to user-writable locations rather than system directories.

### Source or destination not found

Mappings reported under **Invalid Paths**:

- `destination directory does not exist`: re-run with `--create-dest`, or run `--apply` (without `-y`) to be prompted per mapping.
- `source does not exist`: check that your mirror environment variables are set (e.g. `echo $XDG_CONFIG_HOME_MIRROR`), or pull the dotfiles repo first so the source path exists.

### Restoring from a backup

`pull --apply` writes backups under `~/.local/share/dotsync/backups/`:

```sh
ls -la ~/.local/share/dotsync/backups/
cp -r ~/.local/share/dotsync/backups/YYYYMMDDHHMMSS/* ~/.config/
```

### The confirmation prompt appears in scripts

Use `-y/--yes` to skip it (and pair with `--create-dest` if you want missing destinations created):

```sh
dotsync push --apply --yes
dotsync pull --apply --yes --create-dest --quiet
```

### Config file not found

Create one with `dotsync setup` (writes `~/.config/dotsync.toml`), or point at an existing file with `-c`:

```sh
dotsync setup
dotsync -c ~/my-config.toml push
```

If the configuration already lives in your dotfiles repository, write a pointer at it instead of a second copy — see [Config Source](#config-source):

```sh
dotsync setup --source ~/Code/dotfiles/xdg_config_home/dotsync/dotsync.mbp_personal.toml
```

`setup` never replaces an existing config; remove it first, or pass `-c` to write elsewhere.

## Development

```sh
make gate        # the full ship gate: fmt, clippy, test, build
make build       # build target/release/dotsync
make install     # build and install into $XDG_BIN_HOME (or ~/.local/bin)
make release     # on a release tag, arm64 Mac: gate, then attach the binary to its GitHub release
make parity      # differential harness vs an older dotsync (DOTSYNC_ORACLE)
make design      # vendor the token set from ../dotsync-ds and regenerate the token module
make help        # list the targets
```

The targets are deliberately thin: `cargo test` is still the right way to run a single check by hand.

CI (GitHub Actions) runs `make gate` on Linux — the same target you run locally, so the gate has one definition and cannot drift. The macOS gate runs locally: `make release`, on an Apple Silicon Mac with a release tag checked out, runs `make gate` before it builds the binary and attaches it to the tag's GitHub release; the steps are in the [releasing guide](docs/guides/releasing.md).
A change to the plain output or to what a run writes is additionally checked by a differential harness that runs an older dotsync and this checkout against shared fixtures and diffs the output and the files each leaves.

Contributor guidance lives in [`AGENTS.md`](AGENTS.md); architecture decisions and how-it-works explainers live under [`docs/architecture/`](docs/architecture).

## Architecture

dotsync is layered so the **engine computes data and renders nothing** — the plain line renderer, the cockpit, the headless verbs and the tests each draw the same values.

```
              +-----------+     +--------+     +--------+     +-----------------+
  config ---> |  mapping  | --> | engine | --> |  plan  | --> | run (lines)     | --> stdout
  (TOML)      |           |     | (Diff) |     | drift  |     | cockpit (TUI)   | --> terminal
              +-----------+     +--------+     +--------+     | cli verbs       |
                                                  |           +-----------------+
                                                  v
                                   transfer, backups, hooks, sync state
```

The cockpit is drawn with [`cli-ui`](https://github.com/dsaenztagarro/cli-ui), the ratatui widgets every terminal client of [`cli-ds`](https://github.com/dsaenztagarro/cli-ds) shares, and painted from the token set [`dotsync-ds`](https://github.com/dsaenztagarro/dotsync-ds) generates.

See [`AGENTS.md`](AGENTS.md#architecture) for the module map and [`docs/architecture/`](docs/architecture) for the decision records and explainers.

## Contributing

Bug reports and pull requests are welcome at <https://github.com/dsaenztagarro/dotsync>. Please run the full gate (`make gate`) before opening a PR; see [`AGENTS.md`](AGENTS.md) for the workflow.

## License

MIT © David Sáenz — see [LICENSE](LICENSE).
