# 0019. Every glyph is drawn in its icon-font form unless the configuration declares another

**Status:** Accepted · **Scope:** the glyph form (`src/ui/mod.rs`, `src/config/mod.rs`, `src/cli.rs`), the shared widget crate's rule · **Decision:** with nothing declared, a terminal whose locale is UTF-8 draws every glyph in its icon-font form; `[ui] glyphs` declares `nerd`, `unicode` or `ascii` and is the one opt-out; a locale that is not UTF-8 draws ASCII whatever is declared; output that is not a terminal never takes the icon-font form; and the rule is the shared widget crate's, not dotsync's.

This records which form a glyph is drawn in, and where that is decided.
It supersedes the glyph default of [ADR 0006](0006-port-to-rust-on-the-shared-terminal-widgets.md), which drew the plain form unless the icon-font one was declared.

## Context

Every glyph decision in the token set has three forms: the icon-font form for a font carrying Nerd Fonts, a Unicode one, and an ASCII one.
The design pages draw the icon-font form: a ribbon's ends are powerline arrows, U+E0D7 and U+E0B0.
dotsync drew the ASCII form unless `[ui] glyphs = "nerd"` said otherwise, so a person whose terminal draws the arrows saw brackets until they found the setting, and the cockpit read differently from its pages.

A terminal cannot be asked which font it draws with, so any default is wrong on some terminal.
The clients of the shared design system each decided the form themselves, with different defaults, words and locale handling.

## Decision

The pattern is a rich default with one declared opt-out and no detection, as Zellij draws arrow separators by default and offers `simplified_ui` as its one opt-out ([Zellij options](https://zellij.dev/documentation/options.html)).

| Locale in force | `[ui] glyphs` | Form drawn on a terminal |
|---|---|---|
| set, not UTF-8 | anything | `ascii` |
| UTF-8, or none | `nerd`, `unicode` or `ascii` | that form |
| UTF-8, or none | absent | `nerd` |

- **The rule is the shared widget crate's.** `cli_ui::glyph_form` decides the form from the declared one and the locale, `cli_ui::locale` finds the locale in force (the first of `LC_ALL`, `LC_CTYPE` and `LANG` that is set and not empty), and `cli_ui::GlyphForm` is the form with its three spellings. dotsync reads the configuration and the three variables, passes them in, and keeps no copy of the rule, the words or the form.
- **One opt-out, in the configuration.** `[ui] glyphs` is spelled with the token set's own words. Any other word is a configuration error naming the three, as an unknown key is ([ADR 0009](0009-a-configuration-is-self-contained-and-strict.md)). No environment variable or flag stands beside it.
- **The form reaches every glyph:** the change and flag marks, the ticks, the key caps, the spinner, the level marks, and the ribbons' ends the shared widgets draw.
- **The icon-font form is drawn only on a terminal a person reads.** The plain line face, in a pipe, a file, under `CI` or `TERM=dumb`, draws the ASCII form where the rule chose the icon-font one, as it always has; a declared `unicode` stands there. This is dotsync's one addition to the rule, since the rule knows nothing of the output.
- **The `[icons]` overrides still apply on top**, in either renderer.

## Alternatives considered

- **Keep the plain default:** the cockpit would go on contradicting its pages for everyone who never reads the configuration guide.
- **Detect the font:** no terminal reports it, so a guess would be wrong on some terminal and nothing could correct it but the setting this keeps anyway.
- **Give piped output the declared form:** a script, a log or a file read on another machine may meet a font with no icons, and the plain line output is the contract scripts compare.

## Consequences

- **Easy:** a terminal with a Nerd Font draws the cockpit as its pages do, with no configuration, and every client of the design system decides the form the same way.
- **Harder:** a terminal without a Nerd Font shows boxes until `[ui] glyphs = "unicode"` or `"ascii"` is declared; the troubleshooting guide names it.
- **New obligation:** a glyph decision in the token set carries all three forms, so the default can draw it; a glyph missing its icon-font form is a brief to `dotsync-ds`.
- **Open:** the line face on a terminal follows the form as the cockpit does. This reopens if a script is found reading a terminal's output rather than a pipe's.

## References

- Issue [#58](https://github.com/dsaenztagarro/dotsync/issues/58), under the epic [cli-ui#12](https://github.com/dsaenztagarro/cli-ui/issues/12)
- `cli-ui`'s README, *Which form is drawn*, and its `glyph_form` and `locale`
- [Zellij options](https://zellij.dev/documentation/options.html), `simplified_ui`
- [ADR 0006](0006-port-to-rust-on-the-shared-terminal-widgets.md), whose glyph default this supersedes
- [ADR 0009](0009-a-configuration-is-self-contained-and-strict.md), how a configuration refuses a value
- Explainer: [`docs/architecture/tui-cockpit.md`](../tui-cockpit.md), how the cockpit works today
