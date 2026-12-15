# Safety, recovery and troubleshooting

## What protects your files

- **Preview by default.** Nothing is written without `--apply` or a confirmed apply in the cockpit.
- **Confirmation.** An apply lists the differences, then asks `Continue? [y/N]`, and proceeds only on `y`. `-y/--yes` and `-q/--quiet` skip it; with no differences nothing is asked.
- **Backups.** `pull --apply` first copies each file it will overwrite to `$XDG_DATA_HOME/dotsync/backups/YYYYMMDDHHMMSS/` (by default under `~/.local/share`). The 10 most recent are kept.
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

```sh
ls ~/.local/share/dotsync/backups/
cp -R ~/.local/share/dotsync/backups/YYYYMMDDHHMMSS/* ~/.config/
```

## Problems

**`dotsync --version` prints an old version.** An earlier dotsync, such as the Ruby gem, comes first on your `PATH`. Run `which -a dotsync`, then remove it (`gem uninstall dotsync -a -x`) or put the install directory earlier on `PATH`.

**Nothing is applied.** The commands preview by default; add `--apply`.

**A script stops at a prompt.** Add `--yes`, and `--create-dest` if destinations may be missing.

**"Config synced by this run".** A mapping copies the file dotsync read its configuration from, so a rule arrives one run late and a push reverts edits made in the repository. Read the configuration in place with [`source`](configuration.md#source-read-the-configuration-from-the-repository); if the sourced file is itself under a mapping, `ignore` it.

**An unknown key error.** Keys are strict: fix the spelling to one of the keys the error lists.

**Config file not found.** `dotsync setup` writes one, `-c` points at another, and `dotsync setup --source <path>` points at the one in your dotfiles repository.

**Permission denied.** Check the destination is writable (`ls -la ~/.config`), and map to locations your user owns.

**Icons show as boxes.** You set `[ui] glyphs = "nerd"` or Nerd Font `[icons]` without a Nerd Font in the terminal; install one or go back to the defaults.
