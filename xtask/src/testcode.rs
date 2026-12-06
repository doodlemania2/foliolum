//! Finds the test-only code in a Rust source file: items under `#[cfg(test)]`, usually
//! `mod tests { ... }`. The changed-line and size gates leave those lines out, because test code is
//! neither production code to cover nor production code to cap.

/// 1-based inclusive line ranges of `#[cfg(test)]` items in `src`.
pub fn test_ranges(src: &str) -> Vec<(u32, u32)> {
    let bytes = src.as_bytes();
    let masked = mask(bytes);
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(at) = find_from(&masked, b"#[cfg(test)]", from) {
        let after = at + b"#[cfg(test)]".len();
        let end = item_end(&masked, after).unwrap_or(bytes.len().saturating_sub(1));
        out.push((line_of(bytes, at), line_of(bytes, end)));
        from = end.max(after);
    }
    out
}

/// True when `line` (1-based) is inside any of `ranges`.
pub fn in_ranges(ranges: &[(u32, u32)], line: u32) -> bool {
    ranges.iter().any(|(a, b)| (*a..=*b).contains(&line))
}

/// Lines of `src` outside the test ranges.
pub fn non_test_lines(src: &str) -> usize {
    let ranges = test_ranges(src);
    (1..=src.lines().count() as u32).filter(|n| !in_ranges(&ranges, *n)).count()
}

fn find_from(hay: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    hay.get(from..)?.windows(needle.len()).position(|w| w == needle).map(|p| p + from)
}

fn line_of(bytes: &[u8], idx: usize) -> u32 {
    1 + bytes.iter().take(idx).filter(|b| **b == b'\n').count() as u32
}

/// The index of the byte that ends the item starting after an attribute: the `}` closing its first
/// `{ ... }` block, or the `;` of `mod tests;` and `use` lines, whichever comes first.
fn item_end(masked: &[u8], from: usize) -> Option<usize> {
    let mut depth = 0usize;
    for (i, b) in masked.iter().enumerate().skip(from) {
        match b {
            b';' if depth == 0 => return Some(i),
            b'{' => depth += 1,
            b'}' => {
                depth = depth.checked_sub(1)?;
                if depth == 0 {
                    return Some(i);
                }
            }
            _ => {}
        }
    }
    None
}

/// Replaces comments, string and char literal contents with spaces (keeping newlines and the quotes
/// out of the way), so braces and attributes inside them are not read as code.
fn mask(b: &[u8]) -> Vec<u8> {
    let mut out = b.to_vec();
    let mut i = 0;
    while i < b.len() {
        i = match (b[i], b.get(i + 1)) {
            (b'/', Some(b'/')) => blank_until(&mut out, i, |s| s == b'\n'),
            (b'/', Some(b'*')) => blank_block_comment(&mut out, i),
            (b'"', _) => blank_string(&mut out, i),
            (b'r', Some(b'"' | b'#')) if starts_raw_string(b, i) => blank_raw_string(&mut out, i),
            (b'\'', _) => blank_char(&mut out, i),
            _ => i + 1,
        };
    }
    out
}

fn blank(out: &mut [u8], range: std::ops::Range<usize>) {
    for k in range {
        if out[k] != b'\n' {
            out[k] = b' ';
        }
    }
}

fn blank_until(out: &mut [u8], start: usize, stop: impl Fn(u8) -> bool) -> usize {
    let end = out.iter().enumerate().skip(start).find(|(_, b)| stop(**b)).map_or(out.len(), |(i, _)| i);
    blank(out, start..end);
    end
}

fn blank_block_comment(out: &mut [u8], start: usize) -> usize {
    let (mut depth, mut i) = (0usize, start);
    while i < out.len() {
        if out[i..].starts_with(b"/*") {
            depth += 1;
            i += 2;
        } else if out[i..].starts_with(b"*/") {
            depth -= 1;
            i += 2;
            if depth == 0 {
                break;
            }
        } else {
            i += 1;
        }
    }
    blank(out, start..i);
    i
}

fn blank_string(out: &mut [u8], start: usize) -> usize {
    let mut i = start + 1;
    while i < out.len() && out[i] != b'"' {
        i += if out[i] == b'\\' { 2 } else { 1 };
    }
    let end = (i + 1).min(out.len());
    blank(out, start..end);
    end
}

fn starts_raw_string(b: &[u8], i: usize) -> bool {
    let after = b[i + 1..].iter().position(|c| *c != b'#').map(|p| i + 1 + p);
    after.is_some_and(|p| b[p] == b'"') && (i == 0 || !(b[i - 1].is_ascii_alphanumeric() || b[i - 1] == b'_'))
}

fn blank_raw_string(out: &mut [u8], start: usize) -> usize {
    let hashes = out[start + 1..].iter().take_while(|c| **c == b'#').count();
    let mut close = vec![b'"'];
    close.extend(std::iter::repeat_n(b'#', hashes));
    let body = start + 2 + hashes;
    let end = find_from(out, &close, body).map_or(out.len(), |p| p + close.len());
    blank(out, start..end);
    end
}

/// `'x'`, `'\n'`, `'\u{1F600}'` are literals; `'a` in `&'a str` is a lifetime and is left alone.
fn blank_char(out: &mut [u8], start: usize) -> usize {
    let rest = &out[start + 1..];
    let len = if rest.first() == Some(&b'\\') {
        rest.iter().skip(1).position(|c| *c == b'\'').map(|p| p + 2)
    } else {
        let head = String::from_utf8_lossy(rest.get(..4.min(rest.len())).unwrap_or_default()).into_owned();
        head.chars().next().filter(|c| rest.get(c.len_utf8()) == Some(&b'\'')).map(|c| c.len_utf8() + 1)
    };
    match len {
        Some(n) => {
            blank(out, start..start + 1 + n);
            start + 1 + n
        }
        None => start + 1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SRC: &str = "fn a() {}\n\n#[cfg(test)]\nmod tests {\n    fn t() { let s = \"}\"; let c = '{'; }\n    // }\n}\n\nfn b() {}\n";

    #[test]
    fn a_test_module_is_found_by_its_braces_not_by_text_inside_it() {
        assert_eq!(test_ranges(SRC), vec![(3, 7)]);
        assert!(in_ranges(&test_ranges(SRC), 5));
        assert!(!in_ranges(&test_ranges(SRC), 9));
        assert_eq!(non_test_lines(SRC), 4);
    }

    #[test]
    fn a_file_without_test_code_has_no_ranges() {
        assert!(test_ranges("fn a() {}\n").is_empty());
        assert_eq!(non_test_lines("fn a() {}\nfn b() {}\n"), 2);
    }

    #[test]
    fn external_test_modules_and_single_items_end_at_their_own_line() {
        let src = "#[cfg(test)]\nmod tests;\nfn a() {}\n#[cfg(test)]\nfn helper() {\n    1;\n}\nfn b() {}\n";
        assert_eq!(test_ranges(src), vec![(1, 2), (4, 7)]);
    }

    #[test]
    fn raw_strings_lifetimes_and_block_comments_do_not_confuse_the_matcher() {
        let src = "#[cfg(test)]\nmod t {\n    const R: &str = r#\"} \"quoted\" {\"#;\n    /* } /* { */ } */\n    fn f<'a>(x: &'a str) -> char { '\\'' }\n}\nfn after() {}\n";
        assert_eq!(test_ranges(src), vec![(1, 6)]);
    }

    #[test]
    fn an_unterminated_module_runs_to_the_end_of_the_file() {
        assert_eq!(test_ranges("fn a() {}\n#[cfg(test)]\nmod t {\n    fn x() {}\n"), vec![(2, 4)]);
    }

    #[test]
    fn this_file_s_own_test_module_is_recognised() {
        let src = std::fs::read_to_string(crate::root().join("xtask/src/testcode.rs")).unwrap();
        let r = test_ranges(&src);
        assert_eq!(r.len(), 1, "{r:?}");
        assert!(r[0].1 as usize >= src.lines().count() - 1);
    }
}
