# Writing the configuration

dotsync reads one TOML file: `$DOTSYNC_CONFIG`, else `~/.config/dotsync.toml`, or the path given with `-c/--config`.
`dotsync setup` writes a starter one.

The file says which paths on this machine correspond to which paths in your mirror (the dotfiles repository).
Each such pair is a **mapping**.

## 1. Say where the mirror is

Mappings name roots such as `$XDG_CONFIG_HOME_MIRROR`.
Define them under `[vars]` so the configuration does not depend on a shell profile: a run started by a scheduler, or on a machine not set up yet, still finds the mirror.

```toml
[vars]
XDG_CONFIG_HOME_MIRROR = "~/Code/dotfiles/xdg_config_home"
XDG_DATA_HOME_MIRROR   = "~/Code/dotfiles/xdg_data_home"
HOME_MIRROR            = "~/Code/dotfiles/home"
```

- A value may use `~` and variables the environment already has.
- **The environment wins**: a variable your shell exports is never replaced by the configuration's value.
- The five XDG base directories take their standard defaults when unset (`XDG_CONFIG_HOME` is `~/.config`, and so on).
- A variable nothing defines makes every mapping that names it invalid, with the variable named, never a path silently rooted at `/`.

## 2. Add mappings

### Shorthands (recommended)

A shorthand syncs a path under a standard directory in both directions:

```toml
[[sync.home]]
path = ".zshenv"

[[sync.xdg_config]]
only = ["alacritty", "git", "zsh", "starship.toml"]
force = true

[[sync.xdg_config]]
path = "nvim"
force = true
ignore = ["lazy-lock.json"]
```

| Shorthand | Machine | Mirror |
| --- | --- | --- |
| `sync.home` | `$HOME` | `$HOME_MIRROR` |
| `sync.xdg_config` | `$XDG_CONFIG_HOME` | `$XDG_CONFIG_HOME_MIRROR` |
| `sync.xdg_data` | `$XDG_DATA_HOME` | `$XDG_DATA_HOME_MIRROR` |
| `sync.xdg_cache` | `$XDG_CACHE_HOME` | `$XDG_CACHE_HOME_MIRROR` |
| `sync.xdg_bin` | `$XDG_BIN_HOME` | `$XDG_BIN_HOME_MIRROR` |

- `path` is relative to the directory; without it the whole directory is synced.
- `as` names the path differently on the mirror side, for a file kept once per machine:

  ```toml
  [[sync.xdg_config]]
  path = "mise/conf.d/machine.toml"
  as   = "mise/conf.d/laptop.toml"
  ```

### Explicit two-way mappings

For paths outside the standard directories, give both sides:

```toml
[[sync.mappings]]
local  = "$XDG_CONFIG_HOME/nvim"
remote = "$XDG_CONFIG_HOME_MIRROR/nvim"
force  = true
ignore = ["lazy-lock.json"]
```

`push` copies `local` to `remote`; `pull` copies `remote` to `local`.

### One-way mappings

When push and pull need different rules, use `[[push.mappings]]`, `[[pull.mappings]]` and `[[watch.mappings]]` with `src` and `dest`:

```toml
[[pull.mappings]]
src  = "$XDG_CONFIG_HOME_MIRROR/nvim"
dest = "$XDG_CONFIG_HOME/nvim"

[[push.mappings]]
src  = "$XDG_CONFIG_HOME/alacritty"
dest = "$XDG_CONFIG_HOME_MIRROR/alacritty"
only = ["alacritty.toml", "themes"]
```

Every kind can be mixed in one file.
Each command reads the `[[sync.*]]` mappings plus those for its own direction.

## 3. Choose what each mapping moves: `force`, `only`, `ignore`

These apply when the source is a directory, in both directions.

- **`force = true`** removes files in the destination that the source does not have, so the destination mirrors the source.
  With `only`, just the files `only` selects are managed; the rest are left alone.
- **`only = [...]`** transfers just these relative paths or globs from the source, creating parent directories as needed: `["nvim", "zsh"]`, `["bundle/config", "ghc/ghci.conf"]`, `["local.*.plist"]`.
  On a pull, a file an earlier pull placed that `only` no longer selects is removed as an **orphan** (not under `force`, which already mirrors the whole directory, nor a file `ignore` covers or another mapping selects).
- **`ignore = [...]`** excludes relative paths, with everything under them, or globs. `cache` does not cover `cachet`; `cache*` covers both.
  When `only` and `ignore` both match a path, `ignore` wins.

Globs support `*`, `?` and `[charset]`, and mix freely with exact paths.

```toml
[[sync.xdg_config]]
path   = "nvim"
only   = ["lua", "init.lua"]
ignore = ["lua/plugin/packer_compiled.lua"]
force  = true
```

## 4. Run commands after a sync: hooks

A hook runs a shell command after a mapping's files were transferred, only under `--apply`, and only when files changed (or with `--force-hooks`).
A preview lists the hooks it would run.
A failing hook reports an error and never stops the other hooks or mappings.

| Hook | Runs | Valid in |
| --- | --- | --- |
| `post_sync` | after a push or a pull | `[[sync.*]]` |
| `post_push` | after a push | `[[sync.*]]`, `[[push.mappings]]` |
| `post_pull` | after a pull | `[[sync.*]]`, `[[pull.mappings]]` |

A command can use `{files}` (the changed destination files, shell-quoted), `{src}` and `{dest}`.

```toml
[[sync.xdg_bin]]
force = true
hooks = { post_sync = "codesign -s - {files}" }

[[pull.mappings]]
src  = "$DOTFILES_DIR/scripts"
dest = "$HOME/Scripts"

[pull.mappings.hooks]
post_pull = ["codesign -s - {files}", "chmod 700 {files}"]
```

## 5. Share a configuration across machines

### `include`: a shared base plus a per-machine overlay

```toml
# dotsync.mbp_personal.toml
include = "dotsync.base.toml"     # or a list, merged in order

[[sync.xdg_config]]
path = "claude"
only = ["settings.json", "commands"]
```

- The path is relative to the including file; an included file cannot include another.
- Arrays of tables concatenate (base first), tables deep-merge, and on a scalar the overlay wins.

### `source`: read the configuration from the repository

Instead of syncing the configuration file back and forth, make `~/.config/dotsync.toml` a pointer at the copy in your dotfiles repository:

```sh
dotsync setup --source ~/Code/dotfiles/xdg_config_home/dotsync/dotsync.mbp_personal.toml
```

```toml
# ~/.config/dotsync.toml, written by the command above
source = "/Users/you/Code/dotfiles/xdg_config_home/dotsync/dotsync.mbp_personal.toml"
```

- `source` is the only key of the pointer file; the file it names may use `include`, but not another `source`.
- `setup --source` records the path absolute, because a LaunchAgent, cron job or systemd unit has no shell profile to expand a `$VAR` with.
- An edit to the repository copy governs the very next run.

This is the recommended arrangement.
A mapping that syncs the configuration file itself also works, but a rule then reaches the machine one run late, and a push quietly reverts an edit made in the repository; dotsync warns with **"Config synced by this run"** when it sees one.

```
dotfiles/xdg_config_home/dotsync/
  dotsync.base.toml            # shared mappings and hooks
  dotsync.mbp_personal.toml    # include + personal-only mappings
  dotsync.mbp_work.toml        # include + work-only mappings
```

## 6. Adjust how it looks

```toml
[ui]
glyphs = "unicode"  # "nerd" (default, needs a Nerd Font), "unicode" or "ascii"
                    # every mark follows it: ribbon ends, ticks, key caps, spinner

[icons]           # override single marks; "" hides one
force   = "!"     # force enabled
only    = ">"     # only filter
ignore  = "x"     # ignore filter
invalid = "?"     # invalid mapping
hook    = "@"     # hooks configured
diff_created = "+"
diff_updated = "~"
diff_removed = "-"

[colors]          # 256-colour indices for the change kinds
diff_additions     = 34
diff_modifications = 36
diff_removals      = 88
```

Without `[colors]`, the cockpit takes the design system's colours and the plain output the defaults above.
Colour is never written to a pipe, nor when `NO_COLOR` is set.

## Rules worth knowing

- **Keys are strict**: an unknown key is an error naming it and the keys valid there, so a typo such as `ingore` cannot sync the files it meant to exclude.
- **Environment variables** dotsync reads: `DOTSYNC_CONFIG` (configuration path), `NO_COLOR`, `DOTSYNC_NO_TUI` (never open the cockpit), `DOTSYNC_NO_CACHE` (walk the mirror's history on every drift read instead of remembering its answers), and every variable your mappings name.
- Why the configuration is this strict: [ADR 0009](../architecture/decisions/0009-a-configuration-is-self-contained-and-strict.md). How it is resolved: [config resolution](../architecture/config-resolution.md).

## Recipes

```toml
# Neovim, without its lockfile
[[sync.xdg_config]]
path = "nvim"
force = true
ignore = ["lazy-lock.json", ".luarc.json"]

# Shell, without history and caches
[[sync.home]]
path = ".zshenv"

[[sync.xdg_config]]
path = "zsh"
ignore = [".zsh_sessions", ".zsh_history", ".zcompdump"]

# Many tools at once
[[sync.xdg_config]]
only = ["nvim", "alacritty", "git", "zsh", "tmux", "starship.toml"]
force = true
```
