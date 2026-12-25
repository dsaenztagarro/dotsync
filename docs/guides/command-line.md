# Running dotsync from the command line

`push` and `pull` preview by default: no file is written until you pass `--apply` (`-a`), or confirm an apply in the [cockpit](cockpit.md).
`--create-dest` creates missing destination directories even in a preview, and `watch` copies changes as they happen, with no preview.

## Commands

| Command | What it does |
| --- | --- |
| `pull` | Mirror -> machine. `--apply` backs up each file it overwrites first. |
| `push` | Machine -> mirror. |
| `diff` | Preview a push; never applies. |
| `status` | Where the two sides disagree, the mappings and the configuration. Opens the cockpit on a terminal; piped, prints the configuration and mappings. |
| `drift` | One line per file the two sides disagree on, and which way it leans. See [switching machines](switching-machines.md). |
| `mappings` | One line per mapping: flags, scope, path, destination (`-` when it is the path again under the other root). |
| `watch` | Syncs machine -> mirror live as files change, until `ctrl+c`. |
| `setup` (`init`) | Writes a starter configuration, or with `--source <path>` a pointer at one in your dotfiles repository. Never replaces an existing file. |
| `palette` | The colours the screen is drawn with at this terminal's depth. |

`drift`, `mappings` and `palette` take `--json`.

## Narrowing a run to some files

`push`, `pull` and `diff` take paths, on either side, as an absolute path, the tail of a path, or a glob:

```sh
dotsync pull nvim/init.lua --apply      # one file
dotsync push ~/.config/zsh --apply      # one folder
dotsync diff '*.lua'                    # only the Lua files
```

## Flags of `push`, `pull`, `diff`, `status` and `watch`

**Running**

| Flag | Effect |
| --- | --- |
| `-a, --apply` | Apply; without it the command previews. |
| `--dry-run` | Preview explicitly; wins over `--apply`. |
| `-y, --yes` | Skip the confirmation and the create-destination prompts. |
| `--create-dest` | Create missing destination directories, in a preview too. |
| `--force-hooks` | Run hooks even when no file changed. |
| `--fetch` | Ask the mirror's git remote first, so "behind" is true as of now. |
| `-c, --config PATH` | Use another configuration file. |
| `--no-tui` | Plain lines instead of the cockpit. |

**Output** is quiet by default: the differences, plus the invalid mappings, which are always shown.

| Flag | Adds or restricts |
| --- | --- |
| `-v, --verbose` | Every section: options, variables, legends, mappings. |
| `-q, --quiet` | Drops the differences; also skips the confirmation. |
| `--legend`, `--show-mappings`, `--show-env`, `--show-options` | One extra section each. |
| `--only-config`, `--only-mappings` | Just that section. |
| `--diff-content` | A unified diff of each modified file after the differences. |

The flags `--only-diff`, `--trace`, `--no-legend`, `--no-config`, `--no-mappings`, `--no-diff-legend` and `--no-diff` are accepted and do nothing, for scripts written for earlier versions; the differences alone are already the default.

## Scripts and unattended runs

```sh
dotsync pull --apply --yes --create-dest --quiet
```

The cockpit never opens, and plain lines are printed instead, when:

- stdout or stdin is not a terminal (a pipe, a redirect, a capture);
- `--apply`, `--quiet`, `--yes` or `--no-tui` is passed, or `DOTSYNC_NO_TUI` is set;
- `CI` is set, or `TERM` is unset or `dumb`.

`drift` answers in its exit code: `0` the sides agree, `3` they differ and every file leans one way, `4` at least one file needs you to pick a direction.

## Watching

`dotsync watch` watches the source side of every valid `[[sync.*]]` and `[[push.mappings]]` mapping plus any `[[watch.mappings]]`, including new subdirectories, and copies each change to the mirror.
It honours `--create-dest` at start-up but never prompts.

On a terminal it is a screen of events, newest first, beside the mappings it listens to; `q` or `ctrl+c` stops it and prints one line of what it did, then any errors.
A pipe, `--quiet` or `--no-tui` gets a plain stream.
