//! The palette in the binary is the palette in the design system's export.
//!
//! `design/tokens.toml` is vendored from `dotsync-ds`, and `src/ui/tokens.rs`
//! is generated from it by this file: one const per `tier = "decision"`
//! colour, in export order, then one per glyph decision and one per glyph
//! option. Both files are committed, so a review sees a palette change, and
//! this target fails while they disagree, so a hand edit or a refreshed
//! export that was never regenerated cannot reach a build. A hand-maintained
//! token set drifts silently: a role missing from the copy paints nothing and
//! raises no error.
//!
//! A glyph decision carries its three forms, Nerd Font, Unicode and ASCII;
//! a glyph option carries the Nerd Font icon alone, for the marks the design
//! system has an icon for and no decision yet.
//!
//! `UPDATE_TOKENS=1 cargo test --test tokens` rewrites the module instead of
//! checking it.

use std::env;
use std::ffi::OsStr;
use std::fs;
use std::path::Path;

use serde::Deserialize;

const EXPORT: &str = "design/tokens.toml";
const MODULE: &str = "src/ui/tokens.rs";
const REGENERATE: &str = "UPDATE_TOKENS=1 cargo test --test tokens";

#[derive(Deserialize)]
struct Export {
    token: Vec<Entry>,
    #[serde(default)]
    glyph: Vec<GlyphEntry>,
}

#[derive(Deserialize)]
struct GlyphEntry {
    name: String,
    tier: String,
    nerd: Option<String>,
    unicode: Option<String>,
    ascii: Option<String>,
}

#[derive(Deserialize)]
struct Entry {
    name: String,
    tier: String,
    rgb: String,
    indexed: u8,
}

fn escaped(text: &str) -> String {
    text.chars()
        .map(|c| format!("\\u{{{:04x}}}", u32::from(c)))
        .collect()
}

fn codepoints(text: &str) -> String {
    text.chars()
        .map(|c| format!("U+{:04X}", u32::from(c)))
        .collect::<Vec<_>>()
        .join(" ")
}

fn render(export: &str) -> String {
    let export: Export = toml::from_str(export).unwrap_or_else(|error| panic!("{EXPORT}: {error}"));
    let decisions: Vec<&Entry> = export
        .token
        .iter()
        .filter(|entry| entry.tier == "decision")
        .collect();

    let mut out = format!(
        "//! The design system's tokens, generated from `{EXPORT}`.\n\
         //!\n\
         //! Generated; do not edit. This file is rebuilt by\n\
         //! `{REGENERATE}`, and `cargo test --test tokens`\n\
         //! fails while it disagrees with the export.\n\
         \n\
         use super::{{Glyph, Icon, Token}};\n"
    );
    for entry in &decisions {
        let (r, g, b) = parse_rgb(entry);
        out.push_str(&format!(
            "\npub const {}: Token = Token {{\n    \
             name: \"{}\",\n    \
             rgb: (0x{r:02x}, 0x{g:02x}, 0x{b:02x}),\n    \
             indexed: {},\n\
             }};\n",
            const_name(&entry.name),
            entry.name,
            entry.indexed,
        ));
    }
    out.push_str("\npub const DECISIONS: &[Token] = &[\n");
    for entry in &decisions {
        out.push_str(&format!("    {},\n", const_name(&entry.name)));
    }
    out.push_str("];\n");

    for entry in export.glyph.iter().filter(|entry| entry.tier == "decision") {
        let nerd = form(entry, "nerd", entry.nerd.as_deref());
        let unicode = form(entry, "unicode", entry.unicode.as_deref());
        let ascii = form(entry, "ascii", entry.ascii.as_deref());
        assert!(
            ascii.is_ascii(),
            "{EXPORT}: glyph {} has ascii {ascii:?}, which is not ASCII",
            entry.name
        );
        out.push_str(&format!(
            "\n/// {}, {}, or `{ascii}`.\n\
             pub const GLYPH_{}: Glyph = Glyph {{\n    \
             name: \"{}\",\n    \
             nerd: \"{}\",\n    \
             unicode: \"{}\",\n    \
             ascii: {ascii:?},\n\
             }};\n",
            codepoints(nerd),
            codepoints(unicode),
            const_name(&entry.name),
            entry.name,
            escaped(nerd),
            escaped(unicode),
        ));
    }
    for entry in export.glyph.iter().filter(|entry| entry.tier == "option") {
        let nerd = form(entry, "nerd", entry.nerd.as_deref());
        out.push_str(&format!(
            "\n/// {}.\n\
             pub const ICON_{}: Icon = Icon {{\n    \
             name: \"{}\",\n    \
             nerd: \"{}\",\n\
             }};\n",
            codepoints(nerd),
            const_name(&entry.name),
            entry.name,
            escaped(nerd),
        ));
    }
    out
}

fn form<'a>(entry: &GlyphEntry, tier: &str, value: Option<&'a str>) -> &'a str {
    value
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| panic!("{EXPORT}: glyph {} has no {tier} form", entry.name))
}

fn const_name(kebab: &str) -> String {
    kebab.replace('-', "_").to_uppercase()
}

fn parse_rgb(entry: &Entry) -> (u8, u8, u8) {
    let hex = entry
        .rgb
        .strip_prefix('#')
        .filter(|hex| hex.len() == 6 && hex.chars().all(|c| c.is_ascii_hexdigit()))
        .unwrap_or_else(|| {
            panic!(
                "{EXPORT}: token {} has rgb {:?}, not #rrggbb",
                entry.name, entry.rgb
            )
        });
    let channel = |at: usize| u8::from_str_radix(&hex[at..at + 2], 16).unwrap();
    (channel(0), channel(2), channel(4))
}

fn check(generated: &str, committed: &str) -> Result<(), String> {
    if generated == committed {
        return Ok(());
    }
    Err(format!(
        "{MODULE} disagrees with {EXPORT}; it is generated, so regenerate it with `{REGENERATE}`"
    ))
}

fn regenerates(value: Option<&OsStr>) -> bool {
    value.is_some_and(|value| value == "1")
}

#[test]
fn the_rust_token_set_is_derived_from_the_export_and_drift_fails() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let export = fs::read_to_string(root.join(EXPORT)).unwrap_or_else(|e| panic!("{EXPORT}: {e}"));
    let generated = render(&export);
    let module = root.join(MODULE);

    if regenerates(env::var_os("UPDATE_TOKENS").as_deref()) {
        fs::write(&module, &generated).unwrap_or_else(|e| panic!("{}: {e}", module.display()));
        return;
    }
    let committed = fs::read_to_string(&module).unwrap_or_default();
    if let Err(message) = check(&generated, &committed) {
        panic!("{message}");
    }
}

#[test]
fn only_update_tokens_set_to_1_regenerates_and_anything_else_checks() {
    assert!(regenerates(Some(OsStr::new("1"))));
    assert!(!regenerates(None));
    assert!(!regenerates(Some(OsStr::new("0"))));
    assert!(!regenerates(Some(OsStr::new("true"))));
}

#[test]
fn a_disagreement_names_the_module_and_the_command_that_regenerates_it() {
    let generated = render(FIXTURE);
    let hand_edited = generated.replace("indexed: 105", "indexed: 104");

    let message = check(&generated, &hand_edited).unwrap_err();

    assert!(message.contains(MODULE), "{message}");
    assert!(message.contains(REGENERATE), "{message}");
}

#[test]
fn only_decision_colours_become_consts_named_in_screaming_snake_in_export_order() {
    let module = render(FIXTURE);
    let consts: Vec<&str> = consts(&module)
        .into_iter()
        .filter(|name| !name.starts_with("GLYPH") && !name.starts_with("ICON"))
        .collect();

    assert_eq!(consts, ["ACCENT_DIM", "ACCENT", "DECISIONS"]);
    assert!(module.contains("rgb: (0x87, 0x87, 0xaf)"), "{module}");
    assert!(module.contains("indexed: 103"), "{module}");
}

#[test]
fn a_glyph_decision_carries_its_three_forms_and_a_glyph_option_its_icon() {
    let module = render(FIXTURE);
    let glyphs: Vec<&str> = consts(&module)
        .into_iter()
        .filter(|name| name.starts_with("GLYPH") || name.starts_with("ICON"))
        .collect();

    assert_eq!(glyphs, ["GLYPH_STATUS_RUN", "ICON_NF_MD_CIRCLE"]);
    assert!(module.contains("nerd: \"\\u{f0765}\""), "{module}");
    assert!(module.contains("unicode: \"\\u{25cf}\""), "{module}");
    assert!(module.contains("ascii: \"*\""), "{module}");
    assert!(module.contains("/// U+F0765, U+25CF, or `*`."), "{module}");
}

#[test]
#[should_panic(expected = "glyph status-run has no ascii form")]
fn a_glyph_decision_with_no_ascii_form_is_refused() {
    render(&FIXTURE.replace("ascii      = \"*\"\n", ""));
}

/// The name of every const `module` declares, in order.
fn consts(module: &str) -> Vec<&str> {
    module
        .lines()
        .filter_map(|line| line.strip_prefix("pub const "))
        .map(|rest| rest.split(':').next().unwrap())
        .collect()
}

const FIXTURE: &str = r##"
[meta]
generator = "lib/tokens.rb"

[[token]]
name    = "periwinkle"
tier    = "option"
rgb     = "#8787ff"
indexed = 105

[[token]]
name       = "accent-dim"
tier       = "decision"
rgb        = "#8787af"
indexed    = 103
references = "heather"

[[token]]
name    = "accent"
tier    = "decision"
rgb     = "#8787ff"
indexed = 105

[[glyph]]
name       = "nf-md-circle"
tier       = "option"
nerd       = "\U000F0765"

[[glyph]]
name       = "status-run"
tier       = "decision"
references = "nf-md-circle"
nerd       = "\U000F0765"
unicode    = "\U000025CF"
ascii      = "*"
"##;
