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
`--apply --json` without `--yes` is refused: nothing could confirm it.
Add `--fetch` to `status` so that "behind" is true as of now, and `-c PATH` for another configuration.

## The documents

`status --json`:

| Key | Holds |
| --- | --- |
| `drift` | one object per file the sides disagree on: `lean` (`push`, `pull`, `conflict` or `differs`), `held_by` (`machine`, `mirror` or `both`), the absolute `machine` and `mirror` paths, and the `reason` |
| `repositories` | each git repository the mirror lives in: `root`, `branch`, `upstream`, `ahead`, `behind`, `dirty` |
| `caveats` | what to settle before trusting the read, such as a mirror behind its upstream |
| `mappings` | each mapping: `src`, `dest`, `only`, `ignore`, `hooks`, its `flags`, and `invalid`, the reason it is skipped or `null` |
| `configuration` | the `file` to edit, the `pointer` and `includes` it was read through, the `backups` folder, and the `variables` the mappings name |

A preview, `push --json` or `pull --json`:

| Key | Holds |
| --- | --- |
| `direction` | `push` or `pull` |
| `rows` | each change: `kind` (`added`, `modified` or `removed`), `path` as the plain lines print it, the absolute `src` and `dest`, and `orphan` |
| `skipped` | each invalid mapping the run leaves out: `src`, `dest`, `reason`, `fix` |
| `hooks` | each hook the apply would run, as its `command` |

An apply, the same with `--apply --yes`:

| Key | Holds |
| --- | --- |
| `direction` | `push` or `pull` |
| `written`, `removed` | the paths, as the preview's `path` |
| `failed` | each row that was not applied: `path` and `error` |
| `skipped` | as in a preview |
| `hooks` | each hook that ran: `command`, `succeeded`, `stderr` |
| `backup` | the folder holding what a pull replaced, or `null` |

A failure is one object on stderr, and stdout stays empty unless a document was already complete:

```json
{"error":"Config file not found: /home/me/.config/dotsync.toml","next":"dotsync setup -c /home/me/.config/dotsync.toml"}
```

`next` is the command that gets past it, or `null` when `error` names an edit to make.

## The exit codes

| Code | Meaning |
| --- | --- |
| `0` | The command did what was asked; `status` could read both sides. |
| `1` | It could not start or finish; `status` could not compare the two sides. |
| `2` | The command line is not one dotsync accepts. |
| `3` | `status --exit-code`: the sides differ, and every file leans one way. |
| `4` | `status --exit-code`: at least one file needs a direction picked. |

`status` answers `3` and `4` only with `--exit-code`.
An apply exits `0` when some rows failed: read `failed`.

## A worked sequence: apply one file

```sh
dotsync status --json
# {"drift":[{"lean":"push","held_by":"machine","machine":"/home/me/.config/nvim/init.lua", ...}], ...}

dotsync push /home/me/.config/nvim/init.lua --json
# {"direction":"push","rows":[{"kind":"added","path":"$XDG_CONFIG_HOME_MIRROR/nvim/init.lua", ...}], ...}

dotsync push /home/me/.config/nvim/init.lua --json --apply --yes
# {"direction":"push","written":["$XDG_CONFIG_HOME_MIRROR/nvim/init.lua"],"failed":[], ...}

dotsync status --json --exit-code     # exits 0 once the two sides agree
```

1. Read `status --json`, and settle each of its `caveats` first.
2. Take a row's `machine` or `mirror` path. Its `lean` says which command sends it: `push` or `pull`. A `conflict` or `differs` row has no direction of its own: ask the person.
3. Preview with that path, and check `rows` holds what you mean to change.
4. Apply with `--apply --yes`, and check `failed` is empty.
5. Read `status` again.

Why it is built this way, and why there is no MCP server: [ADR 0017](../architecture/decisions/0017-status-is-the-one-read-and-every-answer-has-a-json-face.md).
