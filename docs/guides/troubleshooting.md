# Safety, recovery and troubleshooting

## What protects your files

- **Preview by default.** `push` and `pull` write no file without `--apply` or a confirmed apply in the cockpit. `--create-dest` alone creates missing directories in a preview too, and `watch` copies to the mirror as files change.
- **Confirmation.** An apply lists the differences, then asks `Continue? [y/N]`, and proceeds only on `y`. `-y/--yes` and `-q/--quiet` skip it; with no differences nothing is asked.
- **Backups.** A pull with something to change first copies this machine's side to `$XDG_DATA_HOME/dotsync/backups/YYYYMMDDHHMMSS/` (by default under `~/.local/share`): everything the mappings cover for a whole `pull --apply`, only the files it overwrites when you name paths or apply rows in the cockpit. Files a mapping ignores are not in it. The 10 most recent are kept.
- **Atomic writes.** Files are written to a temporary file and renamed into place, keeping the source's mode. Symlinks are recreated with their target, relative or absolute.
- **No clobbering.** A file where a directory is, or the reverse, is refused with an error.
- **One failure does not stop the run.** A transfer error is reported for its mapping, with a hint, and the remaining mappings carry on; so does a failing hook.

## Invalid mappings

A mapping that cannot run is skipped and listed under **Invalid Paths**, which is shown even under `--quiet`:

```
Invalid Paths (2):
  ~/dotfiles/.config/foo -> ~/.config/foo
    destination directory does not exist . fix: --create-dest
  ~/dotfiles/missing -> ~/elsewhere
    source does not exist . fix: check config or pull first
```

| Reason | Fix |
| --- | --- |
| `source does not exist` | Check the variable it names (`dotsync status` shows each one's value), or `git pull` the mirror so the path exists. |
| `destination directory does not exist` | Usually a mapping added on another machine. Run with `--create-dest`, or `--apply` without `-y` to be asked per mapping (`y` create, `n` skip, `a` create all remaining, `q` stop asking). |
| `source and destination are the same` / `are nested` | Correct the mapping's paths. |

A variable nothing defines also makes its mappings invalid; define it under [`[vars]`](configuration.md#1-say-where-the-mirror-is).

## Restoring from a backup

A backup holds one entry per mapping, named after the last part of its path on this machine: `nvim` for `~/.config/nvim`, `.zshenv` for `~/.zshenv`, and `.config` for a mapping of the whole `~/.config`.
Many of those names start with a dot, so list them with `ls -A`, and copy each one back to where it came from:

```sh
cd ~/.local/share/dotsync/backups/
ls -A                                                   # the backups, by time
ls -A YYYYMMDDHHMMSS                                    # what one holds

cp -R YYYYMMDDHHMMSS/nvim/. ~/.config/nvim/             # a mapped folder
cp YYYYMMDDHHMMSS/.config/git/config ~/.config/git/     # one file of a mapping of ~/.config
```

Two mappings whose paths end in the same name share one entry, so check what a folder holds before copying it whole.

## Problems

**`dotsync --version` prints an old version.** An earlier dotsync, such as the Ruby gem, comes first on your `PATH`. Run `which -a dotsync`, then remove it (`gem uninstall dotsync -a -x`) or put the install directory earlier on `PATH`.

**Nothing is applied.** `push` and `pull` preview by default; add `--apply`.

**A script stops at a prompt.** Add `--yes`, and `--create-dest` if destinations may be missing.

**"Config synced by this run".** A mapping copies the file dotsync read its configuration from, so a rule arrives one run late and a push reverts edits made in the repository. Read the configuration in place with [`source`](configuration.md#source-read-the-configuration-from-the-repository); if the sourced file is itself under a mapping, `ignore` it.

**An unknown key error.** Keys are strict: fix the spelling to one of the keys the error lists.

**Config file not found.** `dotsync setup` writes one, `-c` points at another, and `dotsync setup --source <path>` points at the one in your dotfiles repository.

**Permission denied.** Check the destination is writable (`ls -la ~/.config`), and map to locations your user owns.

**Icons show as boxes.** You set `[ui] glyphs = "nerd"` or Nerd Font `[icons]` without a Nerd Font in the terminal; install one or go back to the defaults.
