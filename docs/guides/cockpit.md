# Using the cockpit

On an interactive terminal, `dotsync` alone, which is `dotsync status`, and a `push` or `pull` preview open a full-screen cockpit instead of printing lines.
It lists what differs, shows the content diff of the row under the cursor, and applies any row alone, in either direction.
When it does not open, and how to stop it opening, is in [the command line guide](command-line.md#scripts-and-unattended-runs).

```
dotsync  >  status                                   1 push . 2 pull . 1 conflict
[ differences 4 ][ mappings 3 ][ config ]
+ 4 files -----------------------------------------------------------------------+
| ! the mirror is 2 commits behind origin/main -- pull the repository first      |
|   [-] conflict $XDG_CONFIG_HOME/zsh/.zshrc                                     |
|   [-] push     $XDG_CONFIG_HOME/zsh/aliases.zsh                                |
| > [-] pull     $XDG_CONFIG_HOME/nvim/init.lua                                  |
|   [-] pull     $XDG_CONFIG_HOME/zsh/remote-only.zsh                            |
+--------------------------------------------------------------------------------+
+ detail . d closes -------------------------------------------------------------+
| path     $XDG_CONFIG_HOME/nvim/init.lua                                        |
| lean     pull -- the mirror is ahead; a pull would carry it to the machine     |
| why      changed in the mirror since the last sync                             |
| mapping  config  nvim                                                          |
|                                                                                |
| diff     @@ -1 +1,2 @@                                                         |
|           set number                                                           |
|          +set relativenumber                                                   |
+--------------------------------------------------------------------------------+
[ <?> help ][ <_> tick ][ <a> apply ][ <p/l> send ][ <g> go to ]
```

## 1. Pick a view

The header names the command and counts the changes, or how many files lean each way.
The row under it names the views, each with how many rows it holds; the current one is filled, or bold where there is no colour.
`g t` moves to the next view and `g T` to the previous one, wrapping at either end. After `g` the footer shows the keys that complete it; `esc` cancels. On a narrow terminal the completions leave before the word `go to` does, and `esc` stays.
On a narrow terminal the row drops its counts, then shortens the other views to their initials, and the footer drops whole hints; `?` always stays and lists every key.

- **Differences** on `dotsync`, or `dotsync status`: every file of a two-way mapping the two sides disagree on, with the way it leans and why. The list appears at once; a row that only the mirror's git history can classify says so and takes its lean when the answer arrives. See [switching machines](switching-machines.md).
- **Differences** on `push` and `pull`: every addition, modification and removal of that run, and on a pull the orphans an `only` filter left behind.
- **Mappings** shows each mapping by scope: the root both sides live under is a column (`config` is `$XDG_CONFIG_HOME` and `$XDG_CONFIG_HOME_MIRROR`), and a destination is drawn only when it is not the same path again.
- **Config** shows the resolved options, each variable with its value and where that came from, the mirror's git repositories, and the hooks a run would fire.

A list longer than its panel scrolls as one window. The panel's top border counts the rows out of sight, above and below (`↑ 12 · 48 ↓`), and says nothing when every row fits. The rows stay where they are while the cursor moves among them, and move only to keep two rows in view beyond it. `ctrl+d` and `ctrl+u` move half the rows in view, `ctrl+f` and `ctrl+b`, or `pgdn` and `pgup`, all of them.

## 2. Read a file's change

The detail panel follows the cursor: the path, its kind or lean, the mapping, and for a file the unified diff.
`d` hides and shows it; `enter` gives it the whole screen, scrolled with the same keys and counted on its top border the same way, and `esc` returns.
There `space` ticks the file and opens the next one, `J` and `K` step between files, `g t` and `g T` leave for the next or previous view, and the title shows whether the file is ticked.

## 3. Apply

1. Tick rows with `space`: the empty box becomes a checked one, and in plain characters `[-]` becomes `[x]`.
2. `a` applies the ticked rows, or the row under the cursor when none is ticked; `A` applies every row.
3. The confirmation says how many files go each way and how many are left alone; only `y` proceeds.

- On `push` and `pull`, `r` sends a row against the run's direction: on a push it keeps the mirror's copy instead.
- On `status`, `a` sends each row the way it leans and leaves `conflict` and `differs` rows alone; `p` pushes and `l` pulls the row under the cursor.

A pull backs up each file it overwrites first, and a mapping's hooks run for its files that changed.
When a write or a hook fails, the screen holds every failure with its cause until a key is pressed.

## Keys

| Key | Action |
| --- | --- |
| `j` / `k`, arrows | move |
| `ctrl+d` / `ctrl+u` | move half a page |
| `ctrl+f` / `ctrl+b`, `pgdn` / `pgup` | move a page: the rows in view |
| `g g` / `G`, `home` / `end` | first / last row |
| `g` | wait for the second key; `esc` cancels |
| `g t` / `g T` | next / previous view, wrapping; from the full screen too |
| `/` | filter; `enter` keeps the query, `esc` clears it |
| `n` / `N` | with a filter kept, the next / previous match, wrapping |
| `d` | hide or show the detail panel |
| `enter` | the detail full screen; `esc` returns |
| `J` / `K` | in the full screen, the next / previous row |
| `space` | tick the row and move to the next, in the list and in the full screen |
| `a` / `A` | apply the ticked rows (or the cursor's) / every row |
| `r` | `push` and `pull`: apply against the run's direction |
| `p` / `l` | `status`: push / pull the row |
| `R` / `f` | read again / fetch the mirror's remote, then read again |
| `?` | the keys and the legend of marks |
| `q`, `ctrl+c` | quit, printing a one-line summary |

## Colour and glyphs

The colours come from the shared terminal design system, in truecolor or 256 colours as the terminal claims, and none when `NO_COLOR` is set.
Every mark, the tab row's and the footer's ribbon ends, the ticks, the key caps and the loading spinner included, is drawn in its Nerd Fonts form unless `[ui] glyphs` declares `unicode` or `ascii`; a terminal whose locale is not UTF-8 draws plain characters whatever is declared. See [the configuration guide](configuration.md#6-adjust-how-it-looks).

How the cockpit works inside: [the cockpit explainer](../architecture/tui-cockpit.md).
