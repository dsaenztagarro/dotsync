//! The design system's tokens, generated from `design/tokens.toml`.
//!
//! Generated; do not edit. This file is rebuilt by
//! `UPDATE_TOKENS=1 cargo test --test tokens`, and `cargo test --test tokens`
//! fails while it disagrees with the export.

use super::{Glyph, Icon, Token};

pub const ACCENT: Token = Token {
    name: "accent",
    rgb: (0x87, 0x87, 0xff),
    indexed: 105,
};

pub const ACCENT_DIM: Token = Token {
    name: "accent-dim",
    rgb: (0x87, 0x87, 0xaf),
    indexed: 103,
};

pub const RULE: Token = Token {
    name: "rule",
    rgb: (0x80, 0x80, 0x80),
    indexed: 244,
};

pub const RIBBON: Token = Token {
    name: "ribbon",
    rgb: (0x44, 0x44, 0x44),
    indexed: 238,
};

pub const RIBBON_KEY: Token = Token {
    name: "ribbon-key",
    rgb: (0x87, 0x87, 0xff),
    indexed: 105,
};

pub const RIBBON_LABEL: Token = Token {
    name: "ribbon-label",
    rgb: (0xbc, 0xbc, 0xbc),
    indexed: 250,
};

pub const TEXT_PRIMARY: Token = Token {
    name: "text-primary",
    rgb: (0xda, 0xda, 0xda),
    indexed: 253,
};

pub const TEXT_SECONDARY: Token = Token {
    name: "text-secondary",
    rgb: (0x80, 0x80, 0x80),
    indexed: 244,
};

pub const TEXT_INVERSE: Token = Token {
    name: "text-inverse",
    rgb: (0x12, 0x12, 0x12),
    indexed: 233,
};

pub const SURFACE: Token = Token {
    name: "surface",
    rgb: (0x12, 0x12, 0x12),
    indexed: 233,
};

pub const ERROR: Token = Token {
    name: "error",
    rgb: (0xd7, 0x5f, 0x5f),
    indexed: 167,
};

pub const NOTICE_SUCCESS: Token = Token {
    name: "notice-success",
    rgb: (0x87, 0xaf, 0x87),
    indexed: 108,
};

pub const NOTICE_WARNING: Token = Token {
    name: "notice-warning",
    rgb: (0xd7, 0xaf, 0x5f),
    indexed: 179,
};

pub const WARNING: Token = Token {
    name: "warning",
    rgb: (0xd7, 0xaf, 0x5f),
    indexed: 179,
};

pub const CHANGE_ADDED: Token = Token {
    name: "change-added",
    rgb: (0x87, 0xaf, 0x87),
    indexed: 108,
};

pub const CHANGE_MODIFIED: Token = Token {
    name: "change-modified",
    rgb: (0x5f, 0xaf, 0xaf),
    indexed: 73,
};

pub const CHANGE_REMOVED: Token = Token {
    name: "change-removed",
    rgb: (0xd7, 0x5f, 0x5f),
    indexed: 167,
};

pub const FLAG_FORCE: Token = Token {
    name: "flag-force",
    rgb: (0xd7, 0xaf, 0x5f),
    indexed: 179,
};

pub const FLAG_INVALID: Token = Token {
    name: "flag-invalid",
    rgb: (0xd7, 0x5f, 0x5f),
    indexed: 167,
};

pub const LEAN_PUSH: Token = Token {
    name: "lean-push",
    rgb: (0x87, 0xaf, 0x87),
    indexed: 108,
};

pub const LEAN_PULL: Token = Token {
    name: "lean-pull",
    rgb: (0x5f, 0xaf, 0xaf),
    indexed: 73,
};

pub const LEAN_CONFLICT: Token = Token {
    name: "lean-conflict",
    rgb: (0xd7, 0xaf, 0x5f),
    indexed: 179,
};

pub const DECISIONS: &[Token] = &[
    ACCENT,
    ACCENT_DIM,
    RULE,
    RIBBON,
    RIBBON_KEY,
    RIBBON_LABEL,
    TEXT_PRIMARY,
    TEXT_SECONDARY,
    TEXT_INVERSE,
    SURFACE,
    ERROR,
    NOTICE_SUCCESS,
    NOTICE_WARNING,
    WARNING,
    CHANGE_ADDED,
    CHANGE_MODIFIED,
    CHANGE_REMOVED,
    FLAG_FORCE,
    FLAG_INVALID,
    LEAN_PUSH,
    LEAN_PULL,
    LEAN_CONFLICT,
];

/// U+F02FC, U+2139, or `i`.
pub const GLYPH_LEVEL_INFO: Glyph = Glyph {
    name: "level-info",
    nerd: "\u{f02fc}",
    unicode: "\u{2139}",
    ascii: "i",
};

/// U+F012C, U+2713, or `+`.
pub const GLYPH_LEVEL_SUCCESS: Glyph = Glyph {
    name: "level-success",
    nerd: "\u{f012c}",
    unicode: "\u{2713}",
    ascii: "+",
};

/// U+F0026, U+26A0, or `!`.
pub const GLYPH_LEVEL_WARN: Glyph = Glyph {
    name: "level-warn",
    nerd: "\u{f0026}",
    unicode: "\u{26a0}",
    ascii: "!",
};

/// U+F0159, U+2716, or `x`.
pub const GLYPH_LEVEL_ERROR: Glyph = Glyph {
    name: "level-error",
    nerd: "\u{f0159}",
    unicode: "\u{2716}",
    ascii: "x",
};

/// U+F0765, U+25CF, or `*`.
pub const GLYPH_STATUS_RUN: Glyph = Glyph {
    name: "status-run",
    nerd: "\u{f0765}",
    unicode: "\u{25cf}",
    ascii: "*",
};

/// U+F1396, U+25D0, or `~`.
pub const GLYPH_STATUS_IDLE_RUN: Glyph = Glyph {
    name: "status-idle-run",
    nerd: "\u{f1396}",
    unicode: "\u{25d0}",
    ascii: "~",
};

/// U+F03E4, U+2016, or `=`.
pub const GLYPH_STATUS_PAUSE: Glyph = Glyph {
    name: "status-pause",
    nerd: "\u{f03e4}",
    unicode: "\u{2016}",
    ascii: "=",
};

/// U+F0766, U+25CB, or `o`.
pub const GLYPH_STATUS_OFF: Glyph = Glyph {
    name: "status-off",
    nerd: "\u{f0766}",
    unicode: "\u{25cb}",
    ascii: "o",
};

/// U+F070B, U+25C6, or `#`.
pub const GLYPH_STATUS_FOCUS: Glyph = Glyph {
    name: "status-focus",
    nerd: "\u{f070b}",
    unicode: "\u{25c6}",
    ascii: "#",
};

/// U+F0374, U+2014, or `-`.
pub const GLYPH_PUNCT_DASH: Glyph = Glyph {
    name: "punct-dash",
    nerd: "\u{f0374}",
    unicode: "\u{2014}",
    ascii: "-",
};

/// U+F01D8, U+2026, or `.`.
pub const GLYPH_PUNCT_ELLIPSIS: Glyph = Glyph {
    name: "punct-ellipsis",
    nerd: "\u{f01d8}",
    unicode: "\u{2026}",
    ascii: ".",
};

/// U+F0311, U+21B5, or `>`.
pub const GLYPH_KEY_ENTER: Glyph = Glyph {
    name: "key-enter",
    nerd: "\u{f0311}",
    unicode: "\u{21b5}",
    ascii: ">",
};

/// U+F1050, U+23B5, or `_`.
pub const GLYPH_KEY_SPACE: Glyph = Glyph {
    name: "key-space",
    nerd: "\u{f1050}",
    unicode: "\u{23b5}",
    ascii: "_",
};

/// U+F0312, U+21E5, or `|`.
pub const GLYPH_KEY_TAB: Glyph = Glyph {
    name: "key-tab",
    nerd: "\u{f0312}",
    unicode: "\u{21e5}",
    ascii: "|",
};

/// U+E0D7, U+2590, or `[`.
pub const GLYPH_RIBBON_OPEN: Glyph = Glyph {
    name: "ribbon-open",
    nerd: "\u{e0d7}",
    unicode: "\u{2590}",
    ascii: "[",
};

/// U+E0B0, U+258C, or `]`.
pub const GLYPH_RIBBON_CLOSE: Glyph = Glyph {
    name: "ribbon-close",
    nerd: "\u{e0b0}",
    unicode: "\u{258c}",
    ascii: "]",
};

/// U+F0132, U+2611, or `x`.
pub const GLYPH_CHECK_ON: Glyph = Glyph {
    name: "check-on",
    nerd: "\u{f0132}",
    unicode: "\u{2611}",
    ascii: "x",
};

/// U+F0131, U+2610, or `-`.
pub const GLYPH_CHECK_OFF: Glyph = Glyph {
    name: "check-off",
    nerd: "\u{f0131}",
    unicode: "\u{2610}",
    ascii: "-",
};

/// U+F005D, U+2191, or `^`.
pub const GLYPH_SCROLL_UP: Glyph = Glyph {
    name: "scroll-up",
    nerd: "\u{f005d}",
    unicode: "\u{2191}",
    ascii: "^",
};

/// U+F0045, U+2193, or `v`.
pub const GLYPH_SCROLL_DOWN: Glyph = Glyph {
    name: "scroll-down",
    nerd: "\u{f0045}",
    unicode: "\u{2193}",
    ascii: "v",
};

/// U+F0A9E U+F0A9F U+F0AA0 U+F0AA1 U+F0AA2 U+F0AA3 U+F0AA4 U+F0AA5, U+280B U+2819 U+2839 U+2838 U+283C U+2834 U+2826 U+2827 U+2807 U+280F, or `|/-\`.
pub const GLYPH_SPINNER: Glyph = Glyph {
    name: "spinner",
    nerd: "\u{f0a9e}\u{f0a9f}\u{f0aa0}\u{f0aa1}\u{f0aa2}\u{f0aa3}\u{f0aa4}\u{f0aa5}",
    unicode: "\u{280b}\u{2819}\u{2839}\u{2838}\u{283c}\u{2834}\u{2826}\u{2827}\u{2807}\u{280f}",
    ascii: "|/-\\",
};

/// U+EA60, U+002B, or `+`.
pub const GLYPH_CHANGE_ADDED: Glyph = Glyph {
    name: "change-added",
    nerd: "\u{ea60}",
    unicode: "\u{002b}",
    ascii: "+",
};

/// U+EA73, U+007E, or `~`.
pub const GLYPH_CHANGE_MODIFIED: Glyph = Glyph {
    name: "change-modified",
    nerd: "\u{ea73}",
    unicode: "\u{007e}",
    ascii: "~",
};

/// U+EB3B, U+002D, or `-`.
pub const GLYPH_CHANGE_REMOVED: Glyph = Glyph {
    name: "change-removed",
    nerd: "\u{eb3b}",
    unicode: "\u{002d}",
    ascii: "-",
};

/// U+F006A, U+0021, or `!`.
pub const GLYPH_FLAG_FORCE: Glyph = Glyph {
    name: "flag-force",
    nerd: "\u{f006a}",
    unicode: "\u{0021}",
    ascii: "!",
};

/// U+F067, U+003E, or `>`.
pub const GLYPH_FLAG_ONLY: Glyph = Glyph {
    name: "flag-only",
    nerd: "\u{f067}",
    unicode: "\u{003e}",
    ascii: ">",
};

/// U+F0209, U+0078, or `x`.
pub const GLYPH_FLAG_IGNORE: Glyph = Glyph {
    name: "flag-ignore",
    nerd: "\u{f0209}",
    unicode: "\u{0078}",
    ascii: "x",
};

/// U+F070E, U+0040, or `@`.
pub const GLYPH_FLAG_HOOKS: Glyph = Glyph {
    name: "flag-hooks",
    nerd: "\u{f070e}",
    unicode: "\u{0040}",
    ascii: "@",
};

/// U+F13CF, U+003F, or `?`.
pub const GLYPH_FLAG_INVALID: Glyph = Glyph {
    name: "flag-invalid",
    nerd: "\u{f13cf}",
    unicode: "\u{003f}",
    ascii: "?",
};

/// U+F02FC.
pub const ICON_NF_MD_INFORMATION: Icon = Icon {
    name: "nf-md-information",
    nerd: "\u{f02fc}",
};

/// U+F012C.
pub const ICON_NF_MD_CHECK: Icon = Icon {
    name: "nf-md-check",
    nerd: "\u{f012c}",
};

/// U+F0026.
pub const ICON_NF_MD_ALERT: Icon = Icon {
    name: "nf-md-alert",
    nerd: "\u{f0026}",
};

/// U+F0159.
pub const ICON_NF_MD_CLOSE_CIRCLE: Icon = Icon {
    name: "nf-md-close_circle",
    nerd: "\u{f0159}",
};

/// U+F0765.
pub const ICON_NF_MD_CIRCLE: Icon = Icon {
    name: "nf-md-circle",
    nerd: "\u{f0765}",
};

/// U+F1396.
pub const ICON_NF_MD_CIRCLE_HALF_FULL: Icon = Icon {
    name: "nf-md-circle_half_full",
    nerd: "\u{f1396}",
};

/// U+F03E4.
pub const ICON_NF_MD_PAUSE: Icon = Icon {
    name: "nf-md-pause",
    nerd: "\u{f03e4}",
};

/// U+F0766.
pub const ICON_NF_MD_CIRCLE_OUTLINE: Icon = Icon {
    name: "nf-md-circle_outline",
    nerd: "\u{f0766}",
};

/// U+F070B.
pub const ICON_NF_MD_RHOMBUS: Icon = Icon {
    name: "nf-md-rhombus",
    nerd: "\u{f070b}",
};

/// U+F0374.
pub const ICON_NF_MD_MINUS: Icon = Icon {
    name: "nf-md-minus",
    nerd: "\u{f0374}",
};

/// U+F01D8.
pub const ICON_NF_MD_DOTS_HORIZONTAL: Icon = Icon {
    name: "nf-md-dots_horizontal",
    nerd: "\u{f01d8}",
};

/// U+F0311.
pub const ICON_NF_MD_KEYBOARD_RETURN: Icon = Icon {
    name: "nf-md-keyboard_return",
    nerd: "\u{f0311}",
};

/// U+F1050.
pub const ICON_NF_MD_KEYBOARD_SPACE: Icon = Icon {
    name: "nf-md-keyboard_space",
    nerd: "\u{f1050}",
};

/// U+F0312.
pub const ICON_NF_MD_KEYBOARD_TAB: Icon = Icon {
    name: "nf-md-keyboard_tab",
    nerd: "\u{f0312}",
};

/// U+F0132.
pub const ICON_NF_MD_CHECKBOX_MARKED: Icon = Icon {
    name: "nf-md-checkbox_marked",
    nerd: "\u{f0132}",
};

/// U+F0131.
pub const ICON_NF_MD_CHECKBOX_BLANK_OUTLINE: Icon = Icon {
    name: "nf-md-checkbox_blank_outline",
    nerd: "\u{f0131}",
};

/// U+F005D.
pub const ICON_NF_MD_ARROW_UP: Icon = Icon {
    name: "nf-md-arrow_up",
    nerd: "\u{f005d}",
};

/// U+F0045.
pub const ICON_NF_MD_ARROW_DOWN: Icon = Icon {
    name: "nf-md-arrow_down",
    nerd: "\u{f0045}",
};

/// U+F0A9E.
pub const ICON_NF_MD_CIRCLE_SLICE_1: Icon = Icon {
    name: "nf-md-circle_slice_1",
    nerd: "\u{f0a9e}",
};

/// U+F0A9F.
pub const ICON_NF_MD_CIRCLE_SLICE_2: Icon = Icon {
    name: "nf-md-circle_slice_2",
    nerd: "\u{f0a9f}",
};

/// U+F0AA0.
pub const ICON_NF_MD_CIRCLE_SLICE_3: Icon = Icon {
    name: "nf-md-circle_slice_3",
    nerd: "\u{f0aa0}",
};

/// U+F0AA1.
pub const ICON_NF_MD_CIRCLE_SLICE_4: Icon = Icon {
    name: "nf-md-circle_slice_4",
    nerd: "\u{f0aa1}",
};

/// U+F0AA2.
pub const ICON_NF_MD_CIRCLE_SLICE_5: Icon = Icon {
    name: "nf-md-circle_slice_5",
    nerd: "\u{f0aa2}",
};

/// U+F0AA3.
pub const ICON_NF_MD_CIRCLE_SLICE_6: Icon = Icon {
    name: "nf-md-circle_slice_6",
    nerd: "\u{f0aa3}",
};

/// U+F0AA4.
pub const ICON_NF_MD_CIRCLE_SLICE_7: Icon = Icon {
    name: "nf-md-circle_slice_7",
    nerd: "\u{f0aa4}",
};

/// U+F0AA5.
pub const ICON_NF_MD_CIRCLE_SLICE_8: Icon = Icon {
    name: "nf-md-circle_slice_8",
    nerd: "\u{f0aa5}",
};

/// U+EA60.
pub const ICON_NF_COD_ADD: Icon = Icon {
    name: "nf-cod-add",
    nerd: "\u{ea60}",
};

/// U+EA73.
pub const ICON_NF_COD_EDIT: Icon = Icon {
    name: "nf-cod-edit",
    nerd: "\u{ea73}",
};

/// U+EB3B.
pub const ICON_NF_COD_REMOVE: Icon = Icon {
    name: "nf-cod-remove",
    nerd: "\u{eb3b}",
};

/// U+F067.
pub const ICON_NF_FA_PLUS: Icon = Icon {
    name: "nf-fa-plus",
    nerd: "\u{f067}",
};

/// U+F006A.
pub const ICON_NF_MD_AUTORENEW: Icon = Icon {
    name: "nf-md-autorenew",
    nerd: "\u{f006a}",
};

/// U+F0209.
pub const ICON_NF_MD_EYE_OFF: Icon = Icon {
    name: "nf-md-eye_off",
    nerd: "\u{f0209}",
};

/// U+F070E.
pub const ICON_NF_MD_RUN: Icon = Icon {
    name: "nf-md-run",
    nerd: "\u{f070e}",
};

/// U+F13CF.
pub const ICON_NF_MD_COG_OFF_OUTLINE: Icon = Icon {
    name: "nf-md-cog_off_outline",
    nerd: "\u{f13cf}",
};

/// U+E0B0.
pub const ICON_NF_PL_LEFT_HARD_DIVIDER: Icon = Icon {
    name: "nf-pl-left_hard_divider",
    nerd: "\u{e0b0}",
};

/// U+E0D7.
pub const ICON_NF_PLE_LEFT_HARD_DIVIDER_INVERSE: Icon = Icon {
    name: "nf-ple-left_hard_divider_inverse",
    nerd: "\u{e0d7}",
};
