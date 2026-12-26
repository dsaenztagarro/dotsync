# Running dotsync from the command line

`dotsync` with no command is `dotsync status`: the [cockpit](cockpit.md) on a terminal, and one line per file the two sides disagree on anywhere else. It takes `status`'s flags, as in `dotsync --fetch`.

`push` and `pull` preview by default: no file is written until you pass `--apply` (`-a`), or confirm an apply in the [cockpit](cockpit.md).
`watch` copies changes as they happen, with no preview.
A destination folder that does not exist yet is created by the apply, and the preview lists what goes in it. A push creates one only inside a git repository, so clone your dotfiles first.

## Commands

| Command | What it does |
| --- | --- |
| `status` | The default. Where the two sides disagree, the mappings and the configuration. Opens the cockpit on a terminal; piped, prints one line per file the two sides disagree on, and which way it leans. See [switching machines](switching-machines.md). |
| `pull` | Mirror -> machine. `--apply` backs up each file it overwrites first. |
| `push` | Machine -> mirror. |
| `watch` | Syncs machine -> mirror live as files change, until `ctrl+c`. |
| `setup` | Writes a starter configuration, or with `--source <path>` a pointer at one in your dotfiles repository. Never replaces an existing file. |
| `palette` | The colours the screen is drawn with at this terminal's depth. |

`status`, `push`, `pull` and `palette` take `--json`; [driving dotsync from an agent](agents.md) describes the documents.

## Narrowing a run to some files

`push` and `pull` take paths, on either side, as an absolute path, the tail of a path, or a glob:

```sh
dotsync pull nvim/init.lua --apply      # one file
dotsync push ~/.config/zsh --apply      # one folder
dotsync push '*.lua'                    # preview only the Lua files
```

## Flags of `push`, `pull`, `status` and `watch`

`push` and `pull` take every flag below but `--fetch`. `status`, and so `dotsync` alone, takes `--config`, `--fetch`, `--no-tui`, `--json` and `--exit-code`; `watch` takes `--config`, `--quiet`, `--verbose` and `--no-tui`. A flag follows its command: `dotsync pull -c PATH`, never `dotsync -c PATH pull`.

**Running**

| Flag | Effect |
| --- | --- |
| `-a, --apply` | Apply; without it the command previews. |
| `-y, --yes` | Skip the confirmation. |
| `--force-hooks` | Run hooks even when no file changed. |
| `--fetch` | `status` only. Ask the mirror's git remote first, so "behind" is true as of now. |
| `-c, --config PATH` | Use another configuration file. |
| `--no-tui` | Plain lines instead of the cockpit. |

**Output** of a `push` or a `pull` is the differences, plus the invalid mappings, which are always shown.

| Flag | Adds or restricts |
| --- | --- |
| `-v, --verbose` | Every section: options, variables, legends, mappings. |
| `-q, --quiet` | Drops the differences; also skips the confirmation. |
| `--diff-content` | A unified diff of each modified file after the differences. |
| `--json` | One JSON document in place of the lines: the rows of a preview, or what an apply did. Needs `--yes` beside `--apply`, and is refused beside the three flags above and `--no-tui`. |

## Scripts and unattended runs

```sh
dotsync pull --apply --yes --quiet
```

The cockpit never opens, and plain lines are printed instead, when:

- stdout or stdin is not a terminal (a pipe, a redirect, a capture);
- `--apply`, `--quiet`, `--yes`, `--json`, `--exit-code` or `--no-tui` is passed, or `DOTSYNC_NO_TUI` is set;
- `CI` is set, or `TERM` is unset or `dumb`.

`status` exits `0` whenever it could read. `status --exit-code` answers in its exit code:

| Code | Meaning |
| --- | --- |
| `0` | The sides agree. Of any other command: everything asked for happened. |
| `1` | It could not compare them, a mirror that is not there among the reasons. Of any other command: it could not start, a file or a hook failed, or every mapping was skipped. |
| `2` | The command line is not one dotsync accepts. |
| `3` | The sides differ, and no file needs you: each leans to a push or to a pull. |
| `4` | At least one file needs you to pick a direction. |

`dotsync --help` lists the same codes.

## Watching

`dotsync watch` watches the source side of every valid `[[sync.*]]` and `[[push.mappings]]` mapping plus any `[[watch.mappings]]`, including new subdirectories, and copies each change to the mirror.
It never prompts.

On a terminal it is a screen of events, newest first, beside the mappings it listens to; `q` or `ctrl+c` stops it and prints one line of what it did, then any errors.
A pipe, `--quiet` or `--no-tui` gets a plain stream.
