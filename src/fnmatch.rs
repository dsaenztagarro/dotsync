//! Ruby's `File.fnmatch` with its default flags, which is what an `only`
//! pattern is matched with: `*` and `?` match `/` like any other character,
//! a backslash escapes, and `[...]` takes ranges and `!`/`^` negation. A
//! pathname-aware glob would change which files a configuration selects.

pub fn fnmatch(pattern: &str, name: &str) -> bool {
    let (pattern, name) = (pattern.as_bytes(), name.as_bytes());
    let (mut px, mut nx) = (0usize, 0usize);
    let mut backtrack: Option<(usize, usize)> = None;

    while px < pattern.len() || nx < name.len() {
        if px < pattern.len() {
            match pattern[px] {
                b'*' => {
                    backtrack = Some((px, nx + 1));
                    px += 1;
                    continue;
                }
                b'?' if nx < name.len() => {
                    px += 1;
                    nx += 1;
                    continue;
                }
                b'[' if nx < name.len() => match match_bracket(pattern, px, name[nx]) {
                    Some((true, after)) => {
                        px = after;
                        nx += 1;
                        continue;
                    }
                    Some((false, _)) => {}
                    // A class with no closing bracket is a literal `[`.
                    None if name[nx] == b'[' => {
                        px += 1;
                        nx += 1;
                        continue;
                    }
                    None => {}
                },
                b'\\' => {
                    if px + 1 < pattern.len() {
                        if nx < name.len() && pattern[px + 1] == name[nx] {
                            px += 2;
                            nx += 1;
                            continue;
                        }
                    } else if nx < name.len() && name[nx] == b'\\' {
                        px += 1;
                        nx += 1;
                        continue;
                    }
                }
                c if nx < name.len() && name[nx] == c && !matches!(c, b'?' | b'[') => {
                    px += 1;
                    nx += 1;
                    continue;
                }
                _ => {}
            }
        }
        match backtrack {
            Some((star, resume)) if resume <= name.len() => {
                px = star;
                nx = resume;
            }
            _ => return false,
        }
    }
    true
}

/// Whether `ch` is in the class opening at `pattern[start]`, and the index
/// past its `]`; `None` when the class never closes.
fn match_bracket(pattern: &[u8], start: usize, ch: u8) -> Option<(bool, usize)> {
    let mut i = start + 1;
    let negate = i < pattern.len() && matches!(pattern[i], b'!' | b'^');
    if negate {
        i += 1;
    }
    let mut member = false;
    let mut first = true;
    while i < pattern.len() {
        let c = pattern[i];
        if c == b']' && !first {
            return Some((member != negate, i + 1));
        }
        first = false;
        if i + 2 < pattern.len() && pattern[i + 1] == b'-' && pattern[i + 2] != b']' {
            if c <= ch && ch <= pattern[i + 2] {
                member = true;
            }
            i += 3;
            continue;
        }
        if c == ch {
            member = true;
        }
        i += 1;
    }
    None
}

pub fn has_glob_meta(s: &str) -> bool {
    s.contains(['*', '?', '['])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_star_matches_across_directory_separators() {
        assert!(fnmatch("/src/*.lua", "/src/a/b/init.lua"));
        assert!(fnmatch("/src/*", "/src/x"));
        assert!(!fnmatch("/src/*.lua", "/src/a.vim"));
        assert!(fnmatch("*", ""));
    }

    #[test]
    fn a_question_mark_matches_exactly_one_character_including_a_separator() {
        assert!(fnmatch("/a?b", "/a/b"));
        assert!(fnmatch("/a?b", "/axb"));
        assert!(!fnmatch("/a?b", "/ab"));
    }

    #[test]
    fn a_class_takes_ranges_and_negation() {
        assert!(fnmatch("/f[a-c].txt", "/fb.txt"));
        assert!(!fnmatch("/f[a-c].txt", "/fd.txt"));
        assert!(fnmatch("/f[!a-c].txt", "/fd.txt"));
        assert!(fnmatch("/f[^a].txt", "/fb.txt"));
        assert!(fnmatch("/f[]x].txt", "/f].txt"));
    }

    #[test]
    fn a_class_that_never_closes_is_a_literal_bracket() {
        assert!(fnmatch("/a[b", "/a[b"));
        assert!(!fnmatch("/a[b", "/ab"));
    }

    #[test]
    fn a_backslash_escapes_the_next_character() {
        assert!(fnmatch("/a\\*b", "/a*b"));
        assert!(!fnmatch("/a\\*b", "/axb"));
    }

    #[test]
    fn a_star_backtracks_until_the_rest_matches() {
        assert!(fnmatch("/a*b*c", "/a/x/b/y/b/c"));
        assert!(!fnmatch("/a*b*c", "/a/x/b/y"));
    }

    #[test]
    fn only_star_question_mark_and_bracket_make_a_pattern() {
        assert!(has_glob_meta("a*"));
        assert!(has_glob_meta("a[b]"));
        assert!(!has_glob_meta("plain/path.txt"));
    }
}
