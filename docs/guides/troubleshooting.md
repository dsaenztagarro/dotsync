# Safety, recovery and troubleshooting

## What protects your files

- **Preview by default.** `push` and `pull` write nothing without `--apply` or a confirmed apply in the cockpit. `watch` copies to the mirror as files change.
- **Confirmation.** An apply lists the differences, then asks `Continue? [y/N]`, and proceeds only on `y`. `-y/--yes` and `-q/--quiet` skip it; with no differences nothing is asked.
- **Backups.** A pull first copies each file or symlink it will overwrite or remove to `$XDG_DATA_HOME/dotsync/backups/YYYYMMDDHHMMSS/` (by default under `~/.local/share`), at its real path, a symlink as a symlink. A file that cannot be copied there is left as it was and reported. A pull that only adds files makes no backup. The 10 most recent are kept.
- **Atomic writes.** Files are written to a temporary file and renamed into place, keeping the source's mode. Symlinks are recreated with their target, relative or absolute.
- **No clobbering.** A file where a directory is, or the reverse, is refused with an error.
- **One failure does not stop the run.** A transfer error is reported for its mapping, with a hint, and the remaining mappings carry on; so does a failing hook.

## Invalid mappings

A mapping that cannot run is skipped and listed under **Invalid Paths**, which is shown even under `--quiet`:

```
Invalid Paths (2):
  $NOT_SET/foo -> ~/.config/foo
    $NOT_SET not set . fix: export it, or define it under [vars]
  ~/dotfiles/missing -> ~/elsewhere
    source does not exist . fix: check config or pull first
```

| Reason | Fix |
| --- | --- |
| `source does not exist` | Check the variable it names (the cockpit's Config view shows each one's value, and `dotsync -v --no-tui` prints them), or `git pull` the mirror so the path exists. |
| `destination folder does not exist, and no git repository holds it` | Clone the mirror's repository. For a mirror that is no repository, create the folder. |
| `one side is a file and the other a directory` | Correct the mapping's paths, or remove the side that is wrong. |
| `source and destination are the same` / `are nested` | Correct the mapping's paths. |

A variable nothing defines also makes its mappings invalid; define it under [`[vars]`](configuration.md#1-say-where-the-mirror-is).

## Restoring from a backup

A backup holds each file and symlink at its real path, the folders above it spelled without links: with `~/.config` a link to `~/dots/config`, what was at `~/.config/nvim/init.lua` is under `dots/config`. Restoring entry by entry puts each one back, first deleting any link or file that now stands in its place or on the way to it. In one shell, name the backup and define the two steps:

```sh
backup=~/.local/share/dotsync/backups/YYYYMMDDHHMMSS
clear_way() { [ "$1" = / ] && return; clear_way "$(dirname "$1")"; if [ -L "$1" ] || [ -f "$1" ]; then rm -f "$1"; fi; }
restore() {
  [ -n "$backup" ] && { [ -L "$backup$1" ] || [ -f "$backup$1" ]; } || { echo "not in this backup: $1" >&2; return 1; }
  clear_way "$1"
  [ -d "$1" ] && { echo "a folder is in the way, move it first: $1" >&2; return 1; }
  mkdir -p "$(dirname "$1")" && cp -PRp "$backup$1" "$1"
}
```

Then restore all of it:

```sh
(cd "${backup:?}" && find . -type f -o -type l) | while IFS= read -r f; do restore "${f#.}"; done
```

Or one file, named by its real path, which is what follows the backup's own path in `find "$backup" -type f -o -type l`:

```sh
restore "$(cd ~ && pwd -P)/.zshenv"
```

`ls ~/.local/share/dotsync/backups` lists the backups by time. A name that is not there restores nothing.

A backup made by v0.7.0 or earlier holds one entry per mapping instead, named after the last part of its path: `nvim` for `~/.config/nvim`, `.config` for a mapping of the whole `~/.config`.
List one with `ls -A` and copy each entry back to where it came from.

## Problems

**`dotsync --version` prints an old version.** An earlier dotsync, such as the Ruby gem, comes first on your `PATH`. Run `which -a dotsync`, then remove it (`gem uninstall dotsync -a -x`) or put the install directory earlier on `PATH`.

**Nothing is applied.** `push` and `pull` preview by default; add `--apply`.

**A script stops at a prompt.** Add `--yes`.

**"Config synced by this run".** A mapping copies the file dotsync read its configuration from, so a rule arrives one run late and a push reverts edits made in the repository. Read the configuration in place with [`source`](configuration.md#source-read-the-configuration-from-the-repository); if the sourced file is itself under a mapping, `ignore` it.

**An unknown key error.** Keys are strict: fix the spelling to one of the keys the error lists.

**Config file not found.** `dotsync setup` writes one, `-c` points at another, and `dotsync setup --source <path>` points at the one in your dotfiles repository.

**Permission denied.** Check the destination is writable (`ls -la ~/.config`), and map to locations your user owns.

**Icons show as boxes.** The cockpit draws Nerd Fonts icons unless told otherwise, and the terminal's font has none: install a Nerd Font, or declare `[ui] glyphs = "unicode"` or `"ascii"`. Nerd Font `[icons]` need one too.
