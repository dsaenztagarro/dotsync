# 0009. A configuration is self-contained and strict

**Status:** Accepted · **Scope:** `src/config`, `src/paths.rs`, `src/mapping.rs` · **Decision:** the configuration can define the variables its paths name, an unset variable invalidates the mapping that names it, an unknown key is an error, and two shorthands remove repetition, every existing configuration still loading as it did.

## Context

Reviewing real configurations showed four ways the format let a person down without saying so:

1. **Every path hangs off an exported variable.** `$XDG_CONFIG_HOME_MIRROR` lives in a shell profile. A run started by a scheduler has no profile, and a new machine has none yet.
2. **An unset variable expanded to nothing.** `$XDG_CONFIG_HOME/nvim` became `/nvim`, a valid-looking path that a run would then read or write.
3. **A misspelled key was ignored.** `ingore = [".zsh_history"]` synced the history file.
4. **A file named differently per machine needed the long form.** Four lines of `local` and `remote` to say "this path, under another name in the mirror".

## Decision

- **`[vars]` defines what the environment does not.** `NAME = "path"`, where the path may use `~` and variables the environment already has. The environment wins, so an exported value is never silently replaced.
- **The XDG base directories default** when unset: `XDG_CONFIG_HOME` is `~/.config`, and likewise data, cache, state and bin.
- **A variable nothing defines invalidates its mapping.** The mapping is skipped with the reason `$NAME not set` and the fix, like any other invalid path, on every surface.
- **An unknown key is a configuration error** naming the key, where it is, and the keys that are valid there: at the top level, in `[sync]`, and in each kind of mapping.
- **`include` takes a list.** Files merge in the order written, then the including file on top. An include still never includes another.
- **`as` renames a shorthand's path in the mirror.** `path = "mise/conf.d/machine.toml"`, `as = "mise/conf.d/laptop.toml"`.
- **`[ui] glyphs`** chooses the glyph set, beside the existing `[icons]` and `[colors]`.
- **An error names the files read on the way to it**, the pointer first, on the blocking screen. The plain message on standard error is unchanged.

## Alternatives considered

- **A new configuration format.** The mapping model is sound and people have configurations. Every change here is additive or turns a silent failure into a stated one.
- **Let `[vars]` win over the environment.** A configuration that overrides an exported variable hides the reason a path resolved where it did. It reopens if someone needs a configuration to pin a root regardless of the shell.
- **Warn on an unknown key and carry on.** A warning scrolls past, and the cost of ignoring this one is files synced that were meant to be excluded.

## Consequences

- **Departs from the Ruby and Go behaviour** in three places: an unset XDG directory resolves to its default where it was empty, a mapping naming an unset variable is skipped where it ran, and a configuration with an unknown key is refused where it loaded.
- **New obligation:** a key added to the format is added to the list of valid keys, or the loader refuses it.
- **Open:** keybindings are fixed. They become configurable, per view, when a second person asks or a default collides with a terminal's own.

## References

- Explainer: [`docs/architecture/config-resolution.md`](../config-resolution.md).
- [ADR 0006](0006-port-to-rust-on-the-shared-terminal-widgets.md), which lists these as the port's deliberate departures.
