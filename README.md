# dotsync

[![CI](https://github.com/dsaenztagarro/dotsync/actions/workflows/ci.yml/badge.svg)](https://github.com/dsaenztagarro/dotsync/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/License-MIT-yellow.svg)](https://opensource.org/licenses/MIT)

> Keep your dotfiles in sync across machines from a single TOML file.

`dotsync` is a single **Rust** binary that synchronizes dotfiles between a machine and a mirror repository, in either direction.
At a terminal it opens a full-screen cockpit: where the two sides disagree and which way each file leans, the content diff of the file under the cursor, and one key to send any file either way.
Piped or scripted, it prints plain lines.

It continues the Ruby gem ([`dotsync-ruby`](https://github.com/dsaenztagarro/dotsync-ruby)) and the Go binary up to v0.6.1 ([`dotsync-go`](https://github.com/dsaenztagarro/dotsync-go)): the same configuration, the same plain output, the same files written.

## What it does

- **Two-way mappings** from one line per path: `[[sync.home]]`, `[[sync.xdg_config]]` and the other XDG shorthands.
- **Drift at a glance**: `dotsync` says which files to push, which to pull, and which changed on both sides.
- **Any file alone, either way**, from the cockpit or with `dotsync push <path>` / `dotsync pull <path>`.
- **Safe by default**: `push` and `pull` write no file until you pass `--apply` or confirm in the cockpit, a pull backs up what it overwrites, and an invalid mapping is always reported, never silently skipped.
- **Filters and hooks**: `force`, `only` and `ignore` with globs, and commands that run after a sync.
- **One configuration for many machines**: a shared base with `include`, read in place from your dotfiles repository with `source`.
- **Live watch**: `dotsync watch` copies changes to the mirror as you make them.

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

On any other platform, or to build a branch, install from a clone.
Building needs a Rust toolchain and SSH access to the private [`cli-ui`](https://github.com/dsaenztagarro/cli-ui) crate.

```sh
git clone https://github.com/dsaenztagarro/dotsync.git
cd dotsync
make install          # into $XDG_BIN_HOME, else ~/.local/bin; PREFIX=... to change
dotsync --version
```

If `--version` prints an older version, an earlier dotsync comes first on your `PATH`: `which -a dotsync` finds it, and `gem uninstall dotsync -a -x` removes the Ruby gem.

At runtime it needs only `git`, and only when the mirror is a git repository.
Not there yet: a Homebrew tap, and a notice when a new version is out.

## Quick start

```sh
dotsync setup                 # writes ~/.config/dotsync.toml
```

Say where your mirror is and what to sync:

```toml
[vars]
XDG_CONFIG_HOME_MIRROR = "~/Code/dotfiles/xdg_config_home"
HOME_MIRROR            = "~/Code/dotfiles/home"

[[sync.home]]
path = ".zshenv"

[[sync.xdg_config]]
only = ["nvim", "git", "zsh"]
force = true
```

Then look before you write:

```sh
dotsync                       # what differs, and which way it leans
dotsync pull                  # preview mirror -> machine
dotsync push --apply          # write machine -> mirror
```

An existing configuration from the Ruby or Go version is read as it is, with three stricter rules: an unknown key is an error, a mapping naming an unset variable is invalid, and an unset XDG directory takes its default ([ADR 0009](docs/architecture/decisions/0009-a-configuration-is-self-contained-and-strict.md)).

## Commands

| Command | |
| --- | --- |
| none, or `status` | where machine and mirror disagree; the cockpit on a terminal, one line a file in a pipe, everything the cockpit shows with `--json` |
| `pull`, `push` | sync one way; preview unless `--apply`; one document with `--json` |
| `watch` | sync to the mirror as files change |
| `setup` | write a starter configuration, or a `--source` pointer |
| `palette` | the colours this terminal gets |

## Guides

- [Writing the configuration](docs/guides/configuration.md): mappings, filters, hooks, variables, `include` and `source`.
- [Command line](docs/guides/command-line.md): every command and flag, narrowing a run, scripts, watch.
- [Using the cockpit](docs/guides/cockpit.md): views, keys, applying.
- [Switching machines](docs/guides/switching-machines.md): which side is ahead, and what to do first.
- [Driving dotsync from an agent](docs/guides/agents.md): the commands, the JSON documents, the exit codes.
- [Safety, recovery and troubleshooting](docs/guides/troubleshooting.md): invalid mappings, backups, common problems.

## Development

`make help` lists the targets, and the [`Makefile`](Makefile) is what each one does; `make gate` is the full ship gate, the same target CI runs.
Releases follow the [releasing guide](docs/guides/releasing.md).

[`AGENTS.md`](AGENTS.md) holds the architecture, the contributor workflow and the design rules; [`docs/architecture/`](docs/architecture) holds the decision records and the how-it-works explainers.

Bug reports and pull requests are welcome; run `make gate` before opening one.

## License

MIT © David Sáenz. See [LICENSE](LICENSE).
