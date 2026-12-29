# Driving dotsync from an agent

A program reaches everything the [cockpit](cockpit.md) shows and does through three commands, each with `--json`.
With `--json` the cockpit never opens, nothing is asked, stdout holds one JSON document on one line, and everything else goes to stderr.

## The commands

| Command | Answers |
| --- | --- |
| `dotsync status --json` | where the two sides disagree, the mirror's repositories, the mappings and the configuration |
| `dotsync push [PATHS]... --json` | the rows a push would change; it writes nothing |
| `dotsync pull [PATHS]... --json` | the rows a pull would change; it writes nothing |
| `dotsync push [PATHS]... --json --apply --yes` | what a push wrote, removed, skipped and failed to write |
| `dotsync pull [PATHS]... --json --apply --yes` | the same for a pull, with the folder holding what it replaced |

A path is a file or a folder on either side, the tail of a path, or a glob, as [on the command line](command-line.md#narrowing-a-run-to-some-files).
A path that matches nothing gives empty `rows` and exit `0`.
`--apply --json` without `--yes` is refused: nothing could confirm it.
Add `--fetch` to `status` so that "behind" is true as of now, and `-c PATH` for another configuration.

Every document names a pair of paths the same way: `machine` and `mirror`, both absolute, whichever direction a run goes. A side with no counterpart is `null`.

## The documents

`status --json`:

| Key | Holds |
| --- | --- |
| `drift` | one object per file the sides disagree on: `lean` (`push`, `pull`, `conflict` or `differs`), `held_by` (`machine`, `mirror` or `both`), `machine`, `mirror`, and the `reason` |
| `repositories` | each git repository the mirror lives in: `root`, `branch`, `upstream`, `ahead`, `behind`, `dirty` |
| `caveats` | what to know before trusting the read, as sentences. A mirror behind its upstream: pull that repository first. A remote `--fetch` could not reach: "behind" is as of the last fetch. A mirror that is not there: clone it. Uncommitted files in the mirror, or commits ahead of its upstream: no action before a sync; they are the mirror's own work to commit or push |
| `mappings` | each mapping: `machine`, `mirror`, `force` (true or false), and the lists `only`, `ignore` and `hooks`. A side naming an unset variable stays as written. Whether a mapping is invalid depends on the direction: read `skipped` in a preview |
| `configuration` | the `file` to edit, the `pointer` (or `null`) and `includes` it was read through, the `backups` folder, and `variables`, one `{"name", "value"}` per variable the mappings name, `value` being `null` when it is not set |

A preview, `push --json` or `pull --json`:

| Key | Holds |
| --- | --- |
| `direction` | `push` or `pull` |
| `rows` | each change: `kind` (`added`, `modified` or `removed`), `machine`, `mirror`, and `orphan`, true for a file a pull removes because its mapping no longer selects it |
| `skipped` | each invalid mapping the run leaves out: `machine`, `mirror`, `reason`, `fix` |
| `hooks` | each hook the apply would run, as its `command` |

An apply, the same with `--apply --yes`:

| Key | Holds |
| --- | --- |
| `direction` | `push` or `pull` |
| `written`, `removed` | each file, as `machine` and `mirror` |
| `failed` | each row that was not applied: `machine`, `mirror` and `error` |
| `skipped` | as in a preview |
| `hooks` | each hook that ran: `command`, `succeeded` (true or false) and its `stderr` |
| `backup` | the folder holding what a pull replaced, or `null` |

A failure is one object on stderr, with `error`, `file` and `next`. Stdout is empty when the command could not start. When it ran and part of it failed, stdout still holds the document, which says what was done:

```json
{"error":"Config file not found: /home/me/.config/dotsync.toml","file":"/home/me/.config/dotsync.toml","next":"dotsync setup -c /home/me/.config/dotsync.toml"}
```

`file` is the configuration file to edit, or the path that could not be read, or `null`. `next` is the command that gets past it, quoted to run as pasted, or `null`.

## The exit codes

| Code | Meaning |
| --- | --- |
| `0` | Everything asked for happened; `status` could read both sides. |
| `1` | It could not start, a file or a hook failed, or every mapping was skipped; `status` could not compare the two sides. |
| `2` | The command line is not one dotsync accepts. |
| `3` | `status --exit-code`: the sides differ, and no file needs a person: each leans to a push or to a pull, which can be a mix of both. |
| `4` | `status --exit-code`: at least one file needs a direction picked. |

`status` answers `3` and `4` only with `--exit-code`.
An apply exits `1` when a row or a hook failed, or when every mapping was skipped: its document is still printed, so read `failed`, `hooks` and `skipped` for which.
Exit `0` is not all there is to read: a mapping skipped beside one that applied leaves exit `0`, so check `written` holds what you meant and `skipped` is empty.

## A worked sequence: apply one file

```sh
dotsync status --json
# {"drift":[{"lean":"push","held_by":"machine","machine":"/home/me/.config/nvim/init.lua", ...}], ...}

dotsync push /home/me/.config/nvim/init.lua --json
# {"direction":"push","rows":[{"kind":"added","machine":"/home/me/.config/nvim/init.lua","mirror":"/home/me/dotfiles/nvim/init.lua", ...}], ...}

dotsync push /home/me/.config/nvim/init.lua --json --apply --yes
# {"direction":"push","written":[{"machine":"/home/me/.config/nvim/init.lua","mirror":"/home/me/dotfiles/nvim/init.lua"}],"failed":[], ...}

dotsync status --json --exit-code     # exits 0 once the two sides agree
```

1. Read `status --json`, and act on those of its `caveats` that ask for something first.
2. Take a row's `machine` or `mirror` path. Its `lean` says which command sends it: `push` or `pull`. A `conflict` or `differs` row has no direction of its own: ask the person. Nothing later will stop you: such a file previews as an ordinary `modified` row in either direction and applies with exit `0`, overwriting the other side, so the lean in `status --json` is the only place the question shows.
3. Preview with that path, and check `rows` holds what you mean to change.
4. Apply with `--apply --yes`, check it exits `0`, and read `written` and `skipped`.
5. Read `status` again.

Why it is built this way, and why there is no MCP server: [ADR 0017](../architecture/decisions/0017-status-is-the-one-read-and-every-answer-has-a-json-face.md).
